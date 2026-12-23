//! Обмен правками между участниками на разных компьютерах.
//!
//! Сервера нет: участники соединяются прямо с программой ведущего. Она
//! слушает порт, только пока ведущий сам открыл документ другим. Войти можно
//! по приглашению: в нём адрес, ключ ведущего и секрет. Соединение защищает
//! протокол Noise, поэтому посторонний в сети не прочитает документ и не
//! выдаст себя ни за ведущего, ни за участника.
//!
//! Пакет не знает, что внутри документа и правок: он передаёт их байтами.

mod address;
mod frame;
mod guest;
mod host;
mod invite;
mod line;
mod message;
mod secure;

pub use address::own_address;
pub use guest::{Guest, Heard};
pub use host::{Arrived, Host, PeerId};
pub use invite::Invite;
pub use message::{
    FromGuest, FromHost, Hello, MAX_NAME, Participant, Refusal, Resume, Right, Welcome,
};
