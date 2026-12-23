//! Документы Word 97–2003 (MS-DOC) и общее описание
//! [`ro_manuscript::Manuscript`].
//!
//! Файл — составной контейнер OLE. Текст лежит в потоке `WordDocument`
//! кусками, оформление — перечнями правок к стилю, таблицы и сноски находятся
//! по номерам знаков. Макросы, связи и внедрённые программы при чтении не
//! запускаются.

mod bins;
mod colors;
mod error;
mod fib;
mod lock;
mod lost;
mod plc;
mod prl;
mod read;
mod standard;
mod strings;
mod text;
mod write;

pub use error::DocError;
pub use read::{Reading, is_doc, read};
pub use write::write;
