//! Общая граница между приложением RustOffice и необязательной службой Relay.
//! Только отдельный сервер принимает входящие подключения.
mod client;
mod profile;
#[cfg(feature = "server")]
mod server;
mod wire;

pub use client::{Registration, join};
pub use profile::{Endpoint, RelayProfile};
#[cfg(feature = "server")]
pub use server::Server;
