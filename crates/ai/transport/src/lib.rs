//! Обмен JSON по HTTP.
//!
//! Запрос можно прервать: соединение закрывается сразу, не дожидаясь ответа.
//! Перенаправления отклоняются, иначе текст документа ушёл бы не тому
//! адресату, которого видел пользователь.

mod address;
pub mod completions;
mod exchange;

pub use address::Address;
pub use exchange::Service;
