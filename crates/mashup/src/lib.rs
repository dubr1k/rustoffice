//! Язык M из Power Query.
//!
//! Движок разбирает и вычисляет запросы, но сам ничего не читает: книга, файлы
//! и сеть приходят через [`Host`], и каждый доступ решает вызывающая сторона.
//! Значения вычисляются сразу, а шаги `let`, поля записей и запросы — по
//! обращению. Ошибка в ячейке таблицы остаётся в этой ячейке.

mod culture;
mod document;
mod eval;
mod fault;
mod host;
mod kind;
mod library;
mod moment;
mod number;
pub mod steps;
pub mod syntax;
mod table;
mod value;

pub use culture::Culture;
pub use document::{Document, Failure, Limits};
pub use fault::Fault;
pub use host::{
    Closed, CurrentItem, DatabaseRequest, FileEntry, Host, PageNode, PageTable, PdfRequest,
    PdfTable, SheetItem, WebRequest,
};
pub use kind::{Base, Kind};
pub use library::names as function_names;
pub use moment::{EXCEL_EPOCH, TICKS_PER_DAY, day_number};
pub use number::number_text;
pub use table::{Names, Table};
pub use value::{Cell, Function, Record, Value};
