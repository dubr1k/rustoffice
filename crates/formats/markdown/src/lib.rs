//! Адаптер Markdown и простого текста.
//!
//! Содержимое не разбирается и не пересобирается: меняется только кодировка
//! при чтении и записи.

mod encoding;
mod error;
mod file;

pub use encoding::Encoding;
pub use error::MarkdownError;
pub use file::MarkdownFile;
