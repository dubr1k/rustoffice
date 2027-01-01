//! Книги Excel 97–2003 (BIFF8) и общее описание книги [`ro_ledger::Ledger`].
//!
//! Файл — составной контейнер OLE, книга в нём лежит потоком записей: сначала
//! общие сведения, затем каждый лист. Макросы, внешние связи и внедрённые
//! программы при чтении не запускаются.
//! Запись зеркальна чтению: книга читается обратно и сверяется.

mod error;
mod ids;
mod links;
mod lock;
mod look;
mod lost;
mod palette;
mod protection;
mod read;
mod record;
mod text;
mod write;

pub use error::XlsError;
pub use read::{Reading, is_xls, read};
pub use write::write;
