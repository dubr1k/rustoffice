//! Совместная работа через собственный RustOffice Relay. Оба редактора
//! соединяются с ним сами. Сквозное шифрование, проверка приглашений и
//! допуск остаются у редакторов. Пакет передаёт документы и правки байтами.

mod connection;
mod frame;
mod guest;
mod host;
mod invite;
mod line;
mod message;
mod secure;

pub use connection::RelayStatus;
pub use guest::{Guest, Heard};
pub use host::{Arrived, Host, PeerId};
pub use invite::Invite;
pub use message::{
    FromGuest, FromHost, Hello, MAX_NAME, Participant, Refusal, Resume, Right, Welcome,
};
pub use ro_relay::RelayProfile;
