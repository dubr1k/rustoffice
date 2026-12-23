//! Адаптер PPTX.
//!
//! Чтение разрешает наследование «образец → макет → слайд». Запись меняет на
//! слайде только положение фигур и затронутые участки текста.

mod blank;
mod chart;
mod compose;
mod error;
mod file;
mod read;
mod write;

pub use error::PptxError;
pub use file::PptxFile;
