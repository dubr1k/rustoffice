//! Исходный текст, который правят как есть: заметка Markdown или файл LaTeX.
//!
//! Модель хранит текст файла без изменений. Что в нём значат знаки разметки,
//! знают пакеты языков.

pub mod code;
mod commands;
mod joint;
mod language;
pub use language::CodeLanguage;
mod source;
mod statistics;

pub use source::{EditError, LineEnding, Operation, Selection, Source, Syntax};

pub type SourceSession = ro_session::Session<Source>;
pub type SourceTransaction = ro_session::Transaction<Source>;
