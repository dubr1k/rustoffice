//! Двоичная запись формул Excel: последовательность токенов Ptg в обратной
//! польской записи. Ею пользуются XLSB (BIFF12) и XLS (BIFF8).
//!
//! Наружу формула выходит текстом в том виде, в каком она лежит в XLSX, со
//! служебными префиксами новых функций. Поэтому дальше её разбирает тот же
//! движок, что и формулы обычных книг.

mod book;
mod catalog;
mod class;
mod deep;
mod layout;
mod read;
mod reference;
mod write;

pub use book::{Listed, NameLink, Names, Registry, TableNames};
pub use catalog::is_toolpak;
pub use layout::Layout;
pub use read::{Body, Source, error_code, error_of};
pub use write::{Encoded, Kind, Target};
