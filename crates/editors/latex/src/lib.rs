//! LaTeX: разбор исходника без исполнения.
//!
//! Исходник делится на знаки, из них собираются структура файла, проект из
//! нескольких файлов и замечания. Команды из текста не выполняются, файлы
//! пакет сам не читает: содержимое соседних файлов даёт владелец.

mod blank;
mod code;
mod contents;
mod edit;
mod highlight;
mod nesting;
mod plain;
mod problem;
mod project;
mod prose;
mod remarks;
mod token;

pub mod bibliography;

pub use blank::blank;
pub use code::Code;
pub use contents::{Contents, FileKind, FileLink, Named, Section, contents, is_document};
pub use edit::{enter, set_title};
pub use highlight::{Tone, highlight};
pub use plain::{letter, plain};
pub use problem::{Problem, ProblemKind};
pub use project::{Absent, Heading, Place, Project, ProjectFile, Shelf, alone, project};
pub use prose::{is_split, prose};
pub use remarks::remarks;
pub use token::{Token, TokenKind};
