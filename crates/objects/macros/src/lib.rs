//! Проект VBA как часть документа: модули с кодом, формы и ссылки.
//!
//! Пакет хранит проект и правит его. Код отсюда никто не запускает: разбор и
//! исполнение живут отдельно и требуют разрешения человека.

mod blank;
mod edit;
mod form;
mod module;
mod project;

pub use blank::Program;
pub use edit::MacroError;
pub use form::{Control, ControlKind, Font, Form, Placement};
pub use module::{Module, ModuleKind};
pub use project::{Project, Protection, Reference, ReferenceKind, says_same};
