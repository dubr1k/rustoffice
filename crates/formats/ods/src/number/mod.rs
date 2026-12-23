//! Числовые форматы: код Excel и описание OpenDocument.
//!
//! Код Excel — это строка из разделов, а OpenDocument хранит каждый раздел
//! отдельным стилем и связывает их условиями.

mod code;
mod locale;
mod read;
mod write;

pub(crate) use read::code;
pub(crate) use write::styles;

/// Цвета, которые у Excel есть по имени.
const COLORS: [(&str, [u8; 3]); 8] = [
    ("Black", [0, 0, 0]),
    ("Blue", [0, 0, 255]),
    ("Cyan", [0, 255, 255]),
    ("Green", [0, 255, 0]),
    ("Magenta", [255, 0, 255]),
    ("Red", [255, 0, 0]),
    ("White", [255, 255, 255]),
    ("Yellow", [255, 255, 0]),
];
