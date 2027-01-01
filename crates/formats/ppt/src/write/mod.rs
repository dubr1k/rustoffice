//! Запись презентации PowerPoint 97–2003.

mod chart;
mod comments;
mod document;
mod fonts;
mod links;
mod loss;
mod macros;
mod masters;
mod numbering;
mod page;
mod records;
mod shapes;
mod slides;
mod steps;
mod table;
mod transition;
mod words;

use ro_codecs::Limits;
use ro_codecs::bytes::Put;
use ro_compound::{Class, Storage};
use ro_i18n::Phrase;
use ro_odraw::write::{Blips, Numbers};
use ro_slides::{Presentation, Shape};

use crate::{PptError, ids, read};
use document::{Entry, Lists};
use fonts::Fonts;
use links::Links;
use loss::{Loss, Losses};
use page::Sheet;
use records::atom;

/// Презентация PowerPoint среди объектов Windows.
const CLASS: Class = [
    0x10, 0x8D, 0x81, 0x64, 0x9B, 0x4F, 0xCF, 0x11, 0x86, 0xEA, 0x00, 0xAA, 0x00, 0xB9, 0x29, 0xE8,
];
/// Номера слайдов и страниц заметок начинаются с этого.
const FIRST: u32 = 256;
/// Больше слайдов чтение не принимает.
const MAX_SLIDES: usize = 5000;
/// Рисунков страниц в одном файле.
const MAX_PAGES: usize = 4094;
/// Отметка открытого файла и имя того, кто его сохранил.
const TOKEN: u32 = 0xE391_C05F;
const USER: &str = "RustOffice";

/// Байты рисунка по имени части.
type Resource<'a> = &'a dyn Fn(&str) -> Option<Vec<u8>>;

/// Всё, что страницы добавляют к общим сведениям презентации.
struct Book<'a> {
    deck: &'a Presentation,
    resource: Resource<'a>,
    fonts: Fonts,
    links: Links,
    losses: Losses,
    numbers: Numbers,
    blips: Blips,
    /// Сколько рисунков страниц уже заведено.
    drawings: u16,
}

/// Поток с объектами. Каждый получает номер, по которому его находят.
#[derive(Default)]
struct Objects(Vec<Vec<u8>>);

impl Objects {
    fn add(&mut self, data: Vec<u8>) -> u32 {
        self.0.push(data);
        // Первый номер занимает описание презентации.
        self.0.len() as u32 + 1
    }

    /// Поток и место сведений о сохранении.
    fn finish(self, document: Vec<u8>, last_slide: u32) -> (Vec<u8>, u32) {
        let mut stream = Vec::new();
        let mut places = Vec::new();
        for own in std::iter::once(document).chain(self.0) {
            places.push(stream.len() as u32);
            stream.put(&own);
        }
        let mut directory = Vec::new();
        // В одной части перечня не больше стольких мест, сколько вмещают
        // двенадцать бит.
        let mut first = 1;
        for part in places.chunks(0xFFF) {
            directory.put_u32(first | (part.len() as u32) << 20);
            part.iter().for_each(|own| directory.put_u32(*own));
            first += part.len() as u32;
        }
        let at = stream.len() as u32;
        stream.put(&atom(ids::DIRECTORY, 0, &directory));
        let edit = stream.len() as u32;
        let mut own = Vec::new();
        own.put_u32(last_slide);
        // Версия формата, прежних сохранений нет.
        own.put_u32(0x0300_0000);
        own.put_u32(0);
        own.put_u32(at);
        own.put_u32(1);
        own.put_u32(places.len() as u32);
        own.put_u16(1);
        own.put_u16(0);
        stream.put(&atom(ids::EDIT, 0, &own));
        (stream, edit)
    }
}

/// Кто и где сохранил файл последним.
fn user(edit: u32) -> Vec<u8> {
    let mut data = Vec::new();
    data.put_u32(0x14);
    data.put_u32(TOKEN);
    data.put_u32(edit);
    data.put_u16(USER.len() as u16);
    data.put_u16(0x03F4);
    data.put(&[3, 0, 0, 0]);
    data.put(USER.as_bytes());
    data.put_u32(8);
    data.put_utf16(USER);
    atom(ids::USER, 0, &data)
}

/// Записывает презентацию, читает её обратно и сверяет слайды.
pub fn write(
    deck: &Presentation,
    resource: Resource<'_>,
    limits: &Limits,
) -> Result<(Vec<u8>, Vec<Phrase>), PptError> {
    if deck
        .custom_shows
        .iter()
        .any(|show| show.name.encode_utf16().count() > document::MAX_NAME)
    {
        return Err(PptError::ShowName);
    }
    let mut used: Vec<usize> = deck
        .slides
        .iter()
        .map(|slide| slide.layout.0 as usize)
        .chain([0])
        .collect();
    used.sort_unstable();
    used.dedup();
    let has_notes = |at: usize| !deck.slides[at].notes.trim().is_empty();
    let count = (0..deck.slides.len()).filter(|at| has_notes(*at)).count();
    let pages = used.len() + deck.slides.len() + count + 1;
    if deck.slides.len() > MAX_SLIDES || pages > MAX_PAGES {
        return Err(PptError::TooLarge);
    }
    let mut book = Book {
        deck,
        resource,
        fonts: Fonts::default(),
        links: Links::new(deck, FIRST..),
        losses: Losses::default(),
        numbers: Numbers::default(),
        blips: Blips::default(),
        drawings: 0,
    };
    if !deck.sections.is_empty() {
        book.losses.add(Loss::Section);
    }
    let mut objects = Objects::default();
    let mut lists = Lists {
        masters: Vec::new(),
        slides: Vec::new(),
        notes: Vec::new(),
        notes_master: 0,
    };
    let mut sheets: Vec<Sheet> = Vec::new();
    for (index, layout) in used.iter().enumerate() {
        let (sheet, data) = book.master(*layout, index);
        lists.masters.push(Entry {
            object: objects.add(data),
            id: sheet.id,
            texts: 0,
            has_more: false,
        });
        sheets.push(sheet);
    }
    let first = sheets.first().cloned().unwrap_or_default();
    if count > 0 {
        let data = book.notes(&first, 0, "…");
        lists.notes_master = objects.add(data);
    }
    let mut said = Vec::with_capacity(deck.slides.len());
    for (index, slide) in deck.slides.iter().enumerate() {
        let id = FIRST + index as u32;
        let place = used.binary_search(&(slide.layout.0 as usize));
        let sheet = place.ok().and_then(|at| sheets.get(at)).unwrap_or(&first);
        let notes = if has_notes(index) { id } else { 0 };
        let own = book.slide(index, slide, sheet, notes);
        lists.slides.push(Entry {
            object: objects.add(own.data),
            id,
            texts: own.texts,
            has_more: own.has_more,
        });
        said.push(own.said);
        if notes != 0 {
            let data = book.notes(sheet, id, &slide.notes);
            lists.notes.push(Entry {
                object: objects.add(data),
                id,
                texts: 0,
                has_more: false,
            });
        }
    }
    let mut pictures = Vec::new();
    let project = match &deck.macros {
        Some(project) => Some(objects.add(macros::storage(project, limits)?)),
        None => None,
    };
    let document = book.document(&lists, &first, project, &mut pictures);
    let last_slide = if deck.slides.is_empty() { 0 } else { FIRST };
    let (stream, edit) = objects.finish(document, last_slide);

    let mut root = Storage::new(CLASS);
    root.set_stream("PowerPoint Document", stream);
    root.set_stream("Current User", user(edit));
    if !pictures.is_empty() {
        root.set_stream("Pictures", pictures);
    }
    ro_compound::set_properties(&mut root, &deck.properties);
    let bytes = ro_compound::write(&root, limits).map_err(|_| PptError::TooLarge)?;
    let root = ro_compound::open(&bytes, limits).map_err(|_| PptError::Unverified)?;
    let again = read(&root, &[]).map_err(|_| PptError::Unverified)?;
    if !ro_macros::says_same(deck.macros.as_ref(), again.macros.as_ref()) {
        return Err(PptError::Macros);
    }
    match is_same(deck, &said, &again.deck) {
        true => Ok((bytes, book.losses.phrases())),
        false => Err(PptError::Unverified),
    }
}

/// Все слайды на месте, вместе с текстом, заметками и скрытием.
fn is_same(deck: &Presentation, said: &[String], again: &Presentation) -> bool {
    let slides = deck.slides.iter().zip(said).zip(&again.slides);
    deck.slides.len() == again.slides.len()
        && deck.same_custom_shows(again)
        && deck.show_options.loops == again.show_options.loops
        && deck.show_options.uses_timings == again.show_options.uses_timings
        && deck.show_options.plays_voice == again.show_options.plays_voice
        && slides.into_iter().all(|((slide, said), again)| {
            let mut text = String::new();
            gather(&again.shapes, &mut text);
            slide.hidden == again.hidden
                && bare(&slide.notes) == bare(&again.notes)
                && bare(said) == bare(&text)
                && table::same_tables(&slide.shapes, &again.shapes)
        })
}

// Кэш поля может измениться между чтениями. Сверяем тип и позицию
// в тексте, чтобы случайная замена на постоянную надпись не прошла проверку.
fn date_mark(output: &mut String, index: u8) {
    output.push_str(&format!("\u{fffc}date{index}\u{fffc}"));
}

fn gather(shapes: &[Shape], output: &mut String) {
    for shape in shapes {
        let cells = shape
            .table
            .iter()
            .flat_map(|table| &table.rows)
            .flat_map(|row| &row.cells)
            .filter(|cell| !cell.is_covered)
            .map(|cell| &cell.text);
        for paragraphs in shape.text.iter().chain(cells) {
            gather_text(paragraphs, output);
        }
        if let Some(group) = &shape.group {
            gather(&group.shapes, output);
        }
    }
}

fn gather_text(paragraphs: &[ro_slides::TextParagraph], output: &mut String) {
    for run in paragraphs.iter().flat_map(|line| &line.runs) {
        if let Some(index) = run.date_format {
            date_mark(output, index);
        } else {
            *output += &run.text;
        }
    }
}

/// Текст без пробелов и управляющих знаков: их запись может заменить.
fn bare(text: &str) -> String {
    let own = text.chars();
    own.filter(|symbol| !symbol.is_whitespace() && !symbol.is_control())
        .collect()
}
