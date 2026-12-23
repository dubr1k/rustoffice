//! Язык VBA: разбор и исполнение. Пакет знает только сам язык. Документы и окно
//! даёт ему программа-хозяин через [`Host`], а до файлов, сети и других программ
//! отсюда не дотянуться.

mod event;
mod fault;
mod host;
mod lexer;
mod library;
mod locale;
mod machine;
mod outline;
mod pause;
mod program;
pub mod syntax;
pub mod value;

pub use event::{Event, News};
pub use fault::{Fault, Message};
pub use host::{Given, Host, InputBox, Location, MessageBox};
pub use lexer::{Token, TokenKind, is_keyword, tokens};
pub use locale::Locale;
pub use machine::{Break, Failure, Limits, Machine, isolated};
pub use outline::{Procedure, ProcedureKind, procedures};
pub use pause::{Call, Paused, Reached, Watched};
pub use program::{Mistake, Program, Source, SourceKind};
pub use syntax::Problem;
