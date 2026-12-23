//! Адаптер DOCX.
//!
//! Чтение строит модель Writer и карту: какой участок XML дал каждый символ.
//! Запись сравнивает документ с исходным и заменяет только изменившиеся
//! участки. Остальной XML и другие части пакета остаются прежними.

mod bands;
mod blank;
mod bookmarks;
mod comments;
mod controls;
mod error;
mod file;
mod protection;
mod read;
mod section;
mod source;
mod sources;
mod spans;
mod turning;
mod wrapping;
mod write;

pub use error::DocxError;
pub use file::DocxFile;
