//! Общая часть документов OpenDocument: архив, стили с наследованием, единицы,
//! свойства файла и сборка нового файла.
//!
//! Текст, таблицы и слайды читают свои пакеты.

mod error;
mod file;
mod meta;
mod names;
mod part;
mod style;
pub mod units;
mod write;

pub use error::OdfError;
pub use file::{Family, OdfFile};
pub use part::Part;
pub use style::{Look, Props, Scope, Style, Styles};
pub use write::{Bundle, NAMESPACES, attribute, setting, text};
