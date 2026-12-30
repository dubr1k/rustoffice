//! Доступ внешних агентов и скриптов к документам.
//!
//! CLI и MCP передают сюда одинаковые запросы и получают одинаковые ответы.
//! Исходники не меняются: любая запись создаёт новую копию. Движок документов
//! об этом пакете не знает.

mod access;
pub mod contract;
mod cursor;
mod engine;
mod failure;
mod ledger;
mod passwords;
pub mod window;

pub use access::Access;
pub use contract::{Request, Response, Tool, tools};
pub use engine::{Call, Draft, Engine, Event, Settings, SlideReview, SlideReviews, proposal_mark};
pub use failure::Failure;
pub use passwords::read_passwords;
