//! Сервер `rustoffice-mcp`.

mod message;
mod server;
mod startup;
mod tools;
mod transport;
mod versions;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1);
    ExitCode::from(startup::run(arguments))
}
