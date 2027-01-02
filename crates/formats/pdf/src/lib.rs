//! Адаптер PDF.
//!
//! Чтение извлекает размеры страниц, текст с координатами и пометки. Запись
//! дописывает новую редакцию объектов в конец файла, исходные байты остаются
//! на своих местах. После удаления страниц файл собирается заново, чтобы их
//! содержимое не осталось внутри. Новый файл собирается из готовых страниц.

mod compose;
mod content;
mod error;
mod extract;
mod file;
mod picture;
mod properties;
mod read;
mod syntax;
mod tables;
mod write;

pub use compose::{Standard, compose};
pub use content::Obstacle;
pub use error::PdfError;
pub use file::PdfFile;
pub use picture::read_picture;
pub use tables::{FoundTable, TableOptions};
pub use write::PageFrame;
