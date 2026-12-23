//! Книга для обмена с другими форматами таблиц: ячейки, оформление, размеры и
//! всё, что лежит на листах.
//!
//! Чужой формат читается в эту книгу, а из неё собирается XLSX. Экспорт идёт
//! обратно. Поэтому каждый формат описывает только себя, а оформление, которого
//! нет в модели окна, не теряется: поворот текста, отступы, группы строк.

mod compare;
mod look;
mod model;
mod names;
mod place;
mod read;
mod write;

pub use look::{Align, Edge, Edges, Fill, Font, Look, Script, Underline, VerticalAlign};
pub use model::{Columns, Entry, Extras, Ledger, Name, Row, Run, Sheet};
pub use read::read;
pub use write::open;
