//! Чтение документа Word 97–2003.

mod drawings;
mod headers;
mod lists;
mod look;
mod notes;
mod paragraphs;
mod pictures;
mod rows;
mod sections;
mod story;
mod styles;

use std::sync::Arc;

use ro_codecs::Limits;
use ro_compound::Storage;
use ro_encryption::Password;
use ro_i18n::Phrase;
use ro_manuscript::{Manuscript, Section};

use crate::bins::Bins;
use crate::fib::{Fib, Part, place};
use crate::lock::{self, Streams};
use crate::lost::{Loss, Lost};
use crate::text::Text;
use crate::{DocError, strings};
use drawings::Drawings;
use lists::Lists;
use notes::Marks;
use styles::Sheet;

const STREAM: &str = "WordDocument";
pub(crate) const MACROS: &str = "Macros";
const OBJECTS: &str = "ObjectPool";

pub fn is_doc(root: &Storage) -> bool {
    root.stream(STREAM).is_some()
}

/// Прочитанный документ.
#[derive(Debug)]
pub struct Reading {
    pub manuscript: Manuscript,
    /// Что не перенесено.
    pub notices: Vec<Phrase>,
    /// Обнаружены объекты, которые не переносятся в рабочую модель.
    pub has_active_content: bool,
    pub lost_protection: bool,
    /// Пароль, которым документ был защищён.
    pub password: Option<Password>,
    /// Проект VBA, если он есть.
    pub macros: Option<Arc<ro_macros::Project>>,
}

/// Всё, что нужно при чтении любой части текста.
struct Reader<'a> {
    fib: &'a Fib,
    table: &'a [u8],
    data: &'a [u8],
    text: &'a Text,
    characters: Bins<'a>,
    paragraphs: Bins<'a>,
    drawings: Drawings<'a>,
    sheet: Sheet,
    lists: Lists,
    /// Разделы с номером знака, на котором они кончаются.
    sections: Vec<(u32, Section)>,
    marks: Marks,
    manuscript: Manuscript,
    lost: Lost,
}

/// Читает документ. Для защищённого пробует пароли по очереди.
pub fn read(root: &Storage, passwords: &[Password]) -> Result<Reading, DocError> {
    let stream = |name: &str| {
        let own = root.stream(name).map(|own| own.to_vec());
        own.unwrap_or_default()
    };
    let text = stream(STREAM);
    let fib = Fib::read(&text)?;
    let mut streams = Streams {
        text,
        table: stream(fib.table_name()),
        data: stream("Data"),
    };
    let password = lock::unlock(&mut streams, &fib, passwords)?;
    // Под паролем скрыта и большая часть оглавления.
    let fib = match password {
        Some(_) => Fib::read(&streams.text)?,
        None => fib,
    };
    let text = Text::read(fib.slice(&streams.table, place::PIECES), &streams.text)?;
    let mut reader = Reader::new(&fib, &streams, &text);
    let macros = root
        .storage(MACROS)
        .map(|project| Arc::new(ro_vba::from_storage(project, &Limits::default())));
    let objects = root.storage(OBJECTS);
    if objects.is_some_and(|objects| objects.entries().next().is_some()) {
        reader.lost.add(Loss::Object);
    }
    reader.settings();
    reader.notes();
    reader.marks();
    reader.body();
    reader.headers();
    let mut manuscript = reader.manuscript;
    manuscript.lists = reader.lists.finish();
    manuscript.properties = ro_compound::properties(root);
    Ok(Reading {
        manuscript,
        has_active_content: reader.lost.contains(Loss::Object),
        lost_protection: reader.lost.contains(Loss::Protection),
        notices: reader.lost.phrases(),
        password,
        macros,
    })
}

impl<'a> Reader<'a> {
    fn new(fib: &'a Fib, streams: &'a Streams, text: &'a Text) -> Self {
        let table = streams.table.as_slice();
        let reviewers = strings::table(fib.slice(table, place::REVIEWERS));
        let mut sheet = Sheet::new(
            strings::fonts(fib.slice(table, place::FONTS)),
            reviewers.into_iter().map(|(name, _)| name).collect(),
        );
        let mut lists = Lists::read(
            fib.open_slice(table, place::LISTS),
            fib.slice(table, place::LIST_CHANGES),
            &sheet,
        );
        let mut manuscript = Manuscript::default();
        let mut lost = Lost::default();
        let styles = fib.slice(table, place::STYLES);
        if sheet
            .read(styles, &mut manuscript, &mut lists, &streams.data)
            .is_none()
        {
            lost.add(Loss::Damaged);
        }
        let characters = fib.slice(table, place::CHARACTER_BINS);
        let paragraphs = fib.slice(table, place::PARAGRAPH_BINS);
        Self {
            fib,
            table,
            data: &streams.data,
            text,
            characters: Bins::read(characters, &streams.text, false),
            paragraphs: Bins::read(paragraphs, &streams.text, true),
            drawings: Drawings::read(fib, table, &streams.text),
            sheet,
            lists,
            sections: sections::read(fib.slice(table, place::SECTIONS), &streams.text),
            marks: Marks::default(),
            manuscript,
            lost,
        }
    }

    /// Настройки всего документа.
    fn settings(&mut self) {
        let data = self.slice(place::SETTINGS);
        let flag = |byte: usize, bit: u8| data.get(byte).is_some_and(|own| own >> bit & 1 != 0);
        self.manuscript.has_even = flag(0, 0);
        if flag(6, 4) || flag(7, 1) {
            self.lost.add(Loss::Protection);
        }
        let step = data
            .get(10..12)
            .map(|own| i32::from(own[0]) | i32::from(own[1]) << 8);
        self.manuscript.tab_step = step.filter(|step| *step > 0);
    }

    fn slice(&self, index: usize) -> &'a [u8] {
        self.fib.slice(self.table, index)
    }

    /// Начало и конец части среди знаков файла.
    fn part(&self, part: Part) -> (u32, u32) {
        let (start, end) = self.fib.part(part);
        let count = self.text.units.len() as u32;
        (start.min(count), end.min(count))
    }

    /// Участок части по номерам от её начала.
    fn within(&self, part: Part, (start, end): (u32, u32)) -> (u32, u32) {
        let (first, last) = self.part(part);
        let place = |own: u32| first.saturating_add(own).min(last);
        (place(start), place(end))
    }

    fn body(&mut self) {
        let (start, end) = self.part(Part::Main);
        let mut cuts = Vec::new();
        self.manuscript.blocks = self.story((start, end), Some(&mut cuts));
        let count = self.manuscript.blocks.len();
        for (index, (_, section)) in self.sections.iter().enumerate() {
            // Конец последнего раздела — конец текста.
            let end = cuts.get(index).copied().unwrap_or(count);
            let mut section = section.clone();
            section.end = end;
            self.manuscript.sections.push(section);
        }
        if let Some(last) = self.manuscript.sections.last_mut() {
            last.end = count;
        }
    }
}
