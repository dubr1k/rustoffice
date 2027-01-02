//! Адаптер XLSX.
//!
//! Чтение загружает книгу вместе с сохранёнными значениями формул. Запись
//! заново читает исходные листы, сравнивает их с книгой в памяти и заменяет
//! изменившиеся фрагменты, в том числе настройки календаря и расчёта.

mod blank;
mod error;
mod external;
mod file;
mod filter_dates;
mod guid;
mod pivot_rules;
mod protection;
mod read;
mod scenarios;
mod structure;
pub mod text;
pub mod units;
mod write;

pub use error::XlsxError;
pub use file::XlsxFile;
pub use read::cells::iso_date;
pub use read::digit;
pub use read::styles::{BUILTIN as BUILTIN_FORMATS, LINES as BORDER_LINES};
pub use scenarios::{value as scenario_value, written as scenario_text};
