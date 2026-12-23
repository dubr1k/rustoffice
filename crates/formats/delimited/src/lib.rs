//! Таблицы, записанные текстом: CSV, TSV и родственные им файлы.
//!
//! Значения распознаются осторожно. Число или дата заменяют текст, только
//! если показываются в ячейке теми же знаками, что и в файле. Поэтому коды с
//! ведущими нулями, длинные номера и телефоны остаются текстом. Текст, похожий
//! на формулу, формулой не становится.

mod cell;
mod error;
mod records;
mod sheet;
mod write;

use ro_codecs::charset::Charset;

pub use cell::Reading;
pub use error::DelimitedError;
pub use records::{DELIMITERS, records};
pub use sheet::fill;
pub use write::{Written, write};

/// Что указал пользователь. Остальное определяется по содержимому.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub charset: Option<Charset>,
    pub delimiter: Option<char>,
    /// Оставить все значения текстом.
    pub is_text: bool,
}

/// Как прочитан файл.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Dialect {
    pub charset: Charset,
    pub delimiter: char,
    pub is_text: bool,
    /// Часть байтов не подошла к кодировке и заменена знаком «�».
    pub has_damage: bool,
}
