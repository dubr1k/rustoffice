//! Запись RTF.
//!
//! Все свойства пишутся полностью: программы, которые не знают стилей, покажут
//! документ так же, как Word.

mod look;
mod paragraph;
mod picture;
mod section;
mod sheet;
mod table;

use ro_i18n::Phrase;
use ro_manuscript::Manuscript;

use crate::{RtfError, read};

struct Writer<'a> {
    manuscript: &'a Manuscript,
    output: String,
    fonts: Vec<String>,
    colors: Vec<[u8; 3]>,
    authors: Vec<String>,
    notices: Vec<Phrase>,
}

/// Записывает документ, читает его обратно и сверяет текст.
pub fn write(manuscript: &Manuscript) -> Result<(Vec<u8>, Vec<Phrase>), RtfError> {
    let mut writer = Writer {
        manuscript,
        output: String::new(),
        fonts: vec![
            manuscript
                .text
                .font
                .clone()
                .unwrap_or_else(|| "Calibri".into()),
        ],
        colors: Vec::new(),
        authors: vec!["Unknown".into()],
        notices: Vec::new(),
    };
    // Таблицы шрифтов и цветов стоят в начале, но известны только в конце.
    writer.body();
    let body = std::mem::take(&mut writer.output);
    writer.styles();
    writer.lists();
    let sheets = std::mem::take(&mut writer.output);
    writer.head();
    let head = std::mem::take(&mut writer.output);
    writer.revisions();
    writer.info();
    let info = writer.output;
    let bytes = [head, sheets, info, body, "}".into()].concat().into_bytes();
    let (again, _) = read(&bytes)?;
    if again.texts() != manuscript.texts() || again.band_texts() != manuscript.band_texts() {
        return Err(RtfError::Unverified);
    }
    Ok((bytes, writer.notices))
}

impl Writer<'_> {
    fn raw(&mut self, text: &str) {
        self.output.push_str(text);
    }

    /// Слово с числом.
    fn word(&mut self, word: &str, value: i32) {
        self.output.push('\\');
        self.output.push_str(word);
        self.output.push_str(&value.to_string());
    }

    /// Текст без управляющих слов. Всё, кроме ASCII, пишется номерами Юникода.
    fn text(&mut self, text: &str) {
        for symbol in text.chars() {
            match symbol {
                '\\' | '{' | '}' => {
                    self.output.push('\\');
                    self.output.push(symbol);
                }
                '\t' => self.raw("\\tab "),
                '\n' => self.raw("\\line "),
                ' '..='~' => self.output.push(symbol),
                _ if symbol.is_control() => {}
                _ => {
                    for unit in symbol.encode_utf16(&mut [0; 2]) {
                        self.word("u", i32::from(*unit as i16));
                        self.output.push('?');
                    }
                }
            }
        }
    }

    fn color(&mut self, color: [u8; 3]) -> i32 {
        number(&mut self.colors, color) + 1
    }

    fn font(&mut self, name: &str) -> i32 {
        number(&mut self.fonts, name.to_owned())
    }

    fn author(&mut self, name: &str) -> i32 {
        match name.is_empty() {
            true => 0,
            false => number(&mut self.authors, name.to_owned()),
        }
    }

    fn notice(&mut self, notice: Phrase) {
        if !self.notices.contains(&notice) {
            self.notices.push(notice);
        }
    }
}

/// Место значения в списке. Новое добавляется в конец.
fn number<T: PartialEq>(known: &mut Vec<T>, value: T) -> i32 {
    let place = known.iter().position(|one| *one == value);
    let place = place.unwrap_or_else(|| {
        known.push(value);
        known.len() - 1
    });
    place as i32
}
