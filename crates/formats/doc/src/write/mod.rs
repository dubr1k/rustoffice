//! Запись документа Word 97–2003.
//!
//! Весь текст лежит одним куском в UTF-16, оформление — страницами правок
//! после него. Номера знаков известны сразу, поэтому части документа идут по
//! порядку, а перечни мест копятся по ходу.

mod fields;
mod head;
mod inline;
mod lists;
mod look;
mod loss;
mod marks;
mod names;
mod notes;
mod pages;
mod paragraph;
mod pictures;
mod prls;
mod sections;
mod settings;
mod story;
mod styles;
mod table;
mod text;

use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::bytes::Put;
use ro_compound::{Class, Node, Storage};
use ro_i18n::Phrase;
use ro_macros::Project;
use ro_manuscript::{Manuscript, TextLook};
use ro_odraw::write::{Blips, Numbers};

use crate::fib::{Part, place};
use crate::read::MACROS;
use crate::{DocError, read};
use fields::Fields;
use head::Directory;
use loss::Losses;
use marks::Marks;
use names::Names;
use notes::Lead;
use pictures::Sheet;
use styles::Slots;
use text::Text;

/// Документ Word среди объектов Windows.
const CLASS: Class = [
    0x06, 0x09, 0x02, 0, 0, 0, 0, 0, 0xC0, 0, 0, 0, 0, 0, 0, 0x46,
];
/// Поток короче этого лежал бы среди мелких, а Word ждёт его отдельно.
const MIN_STREAM: usize = 4096;
/// Больше знаков в одном куске не адресуется.
const MAX_UNITS: usize = 0x0FFF_FFFF;
const FONT: &str = "Times New Roman";

/// Части документа по порядку текста и перечни их полей.
const PARTS: [(Part, usize); 5] = [
    (Part::Main, place::FIELDS),
    (Part::Footnotes, place::FOOTNOTE_FIELDS),
    (Part::Headers, place::HEADER_FIELDS),
    (Part::Comments, place::COMMENT_FIELDS),
    (Part::Endnotes, place::ENDNOTE_FIELDS),
];

struct Writer<'a> {
    manuscript: &'a Manuscript,
    slots: Slots,
    names: Names,
    text: Text,
    /// Поток данных: рисунки в строке и длинные перечни правок.
    data: Vec<u8>,
    directory: Directory,
    /// Часть, которая сейчас пишется, и номер её первого знака.
    part: Part,
    start: u32,
    counts: [u32; 7],
    fields: Fields,
    /// Вложенность полей.
    depth: usize,
    marks: Marks,
    footnotes: Vec<(u32, usize, TextLook)>,
    endnotes: Vec<(u32, usize, TextLook)>,
    lead: Option<Lead>,
    note_look: TextLook,
    /// Концы разделов и их описания.
    sections: Vec<(u32, Vec<u8>)>,
    blips: Blips,
    numbers: Numbers,
    sheets: [Sheet; 2],
    losses: Losses,
}

/// Записывает документ, читает его обратно и сверяет текст.
pub fn write(
    manuscript: &Manuscript,
    macros: Option<&Arc<Project>>,
    limits: &Limits,
) -> Result<(Vec<u8>, Vec<Phrase>), DocError> {
    let mut writer = Writer::new(manuscript);
    writer.parts();
    if writer.text.units.len() > MAX_UNITS {
        return Err(DocError::TooLarge);
    }
    let stream = writer.stream();
    if stream.len().max(writer.data.len()) > i32::MAX as usize {
        return Err(DocError::TooLarge);
    }
    let mut root = Storage::new(CLASS);
    let full = |mut stream: Vec<u8>| {
        stream.resize(stream.len().max(MIN_STREAM), 0);
        stream
    };
    root.set_stream("WordDocument", stream);
    root.set_stream("1Table", full(writer.directory.stream));
    if !writer.data.is_empty() {
        root.set_stream("Data", full(writer.data));
    }
    if let Some(project) = macros {
        let own = ro_vba::to_storage(project, limits).map_err(|_| DocError::Macros)?;
        root.set(MACROS, Node::Storage(own));
    }
    ro_compound::set_properties(&mut root, &manuscript.properties);
    let bytes = ro_compound::write(&root, limits).map_err(|_| DocError::TooLarge)?;
    let again = ro_compound::open(&bytes, limits).map_err(|_| DocError::Unverified)?;
    let again = read(&again, &[]).map_err(|_| DocError::Unverified)?;
    if !ro_macros::says_same(macros, again.macros.as_ref()) {
        return Err(DocError::Macros);
    }
    let again = again.manuscript;
    if again.texts() != manuscript.texts() || again.band_texts() != manuscript.band_texts() {
        return Err(DocError::Unverified);
    }
    Ok((bytes, writer.losses.phrases()))
}

/// Перечень мест. Последнее закрывает его.
fn plc(places: impl IntoIterator<Item = u32>) -> Vec<u8> {
    let mut output = Vec::new();
    places.into_iter().for_each(|place| output.put_u32(place));
    output
}

impl<'a> Writer<'a> {
    fn new(manuscript: &'a Manuscript) -> Self {
        Self {
            manuscript,
            slots: Slots::new(manuscript),
            names: Names::new(manuscript.text.font.as_deref().unwrap_or(FONT)),
            text: Text::default(),
            data: Vec::new(),
            directory: Directory::default(),
            part: Part::Main,
            start: 0,
            counts: [0; 7],
            fields: Fields::default(),
            depth: 0,
            marks: Marks::default(),
            footnotes: Vec::new(),
            endnotes: Vec::new(),
            lead: None,
            note_look: TextLook::default(),
            sections: Vec::new(),
            blips: Blips::default(),
            numbers: Numbers::default(),
            sheets: Default::default(),
            losses: Losses::default(),
        }
    }

    /// Текст всех частей по порядку.
    fn parts(&mut self) {
        for (part, table) in PARTS {
            self.part = part;
            self.start = self.text.at();
            match part {
                Part::Main => self.body(),
                Part::Footnotes => self.footnotes(),
                Part::Headers => self.bands(),
                Part::Comments => self.comments(),
                _ => self.endnotes(),
            }
            let count = self.text.at() - self.start;
            self.counts[part as usize] = count;
            let fields = self.fields.table(part, count);
            self.directory.put(table, &fields);
        }
        let end = self.text.at();
        if end > self.counts[Part::Main as usize] {
            // За последней частью стоит ещё один абзац.
            self.guard();
        }
        if let Some([names, starts, ends]) = self.marks.bookmarks(end) {
            self.directory.put(place::BOOKMARK_NAMES, &names);
            self.directory.put(place::BOOKMARK_STARTS, &starts);
            self.directory.put(place::BOOKMARK_ENDS, &ends);
        }
        if let Some([tags, starts, ends]) = self.marks.remarks(end) {
            self.directory.put(place::COMMENT_NAMES, &tags);
            self.directory.put(place::COMMENT_STARTS, &starts);
            self.directory.put(place::COMMENT_ENDS, &ends);
        }
    }

    /// Поток текста со страницами оформления и описаниями разделов. Попутно
    /// дописываются остальные таблицы.
    fn stream(&mut self) -> Vec<u8> {
        let mut stream = vec![0; head::TEXT];
        for unit in &self.text.units {
            stream.put_u16(*unit);
        }
        let text = stream.len();
        let base = head::TEXT as u32;
        for (kind, spans, index) in [
            (
                pages::Kind::Characters,
                &self.text.runs,
                place::CHARACTER_BINS,
            ),
            (
                pages::Kind::Paragraphs,
                &self.text.paragraphs,
                place::PARAGRAPH_BINS,
            ),
        ] {
            let list = pages::write(kind, spans, base, &mut stream);
            self.directory.put(index, &list);
        }
        let mut sections = plc([0]);
        for (end, _) in &self.sections {
            sections.put_u32(*end);
        }
        for (_, data) in &self.sections {
            sections.put_u16(0);
            sections.put_u32(stream.len() as u32);
            sections.put(&[0; 6]);
            stream.put_u16(data.len() as u16);
            stream.put(data);
        }
        self.directory.put(place::SECTIONS, &sections);
        self.drawings(&mut stream);
        self.tables(base);
        stream.resize(stream.len().max(MIN_STREAM), 0);
        let head = self.directory.head(&self.counts, text, stream.len());
        stream[..head.len()].copy_from_slice(&head);
        stream
    }

    /// Стили, списки, имена и настройки.
    fn tables(&mut self, base: u32) {
        let (manuscript, names) = (self.manuscript, &mut self.names);
        let styles = styles::write(manuscript, &self.slots, names);
        self.directory.put(place::STYLES, &styles);
        if !manuscript.lists.is_empty() {
            let [heads, levels] = lists::descriptions(manuscript, &self.slots, names);
            self.directory.put(place::LISTS, &heads);
            // Уровни идут сразу за описаниями и отдельного места не имеют.
            self.directory.stream.put(&levels);
            let references = lists::references(manuscript);
            self.directory.put(place::LIST_CHANGES, &references);
        }
        // Шрифты и имена известны только после стилей и списков.
        self.directory.put(place::FONTS, &names.font_table());
        self.directory.put(place::REVIEWERS, &names.author_table());
        self.directory.put(place::THREADS, &names.threads());
        self.directory
            .put(place::SETTINGS, &settings::write(manuscript));
        let labels = names::strings(&[""; settings::LABELS]);
        self.directory.put(place::LABELS, &labels);
        // Текст лежит одним куском.
        let mut piece = plc([0, self.text.at()]);
        piece.put_u16(0);
        piece.put_u32(base);
        piece.put_u16(0);
        let mut pieces = vec![2];
        pieces.put_u32(piece.len() as u32);
        pieces.put(&piece);
        self.directory.put(place::PIECES, &pieces);
    }
}
