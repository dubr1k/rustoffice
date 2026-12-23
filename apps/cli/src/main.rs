//! Команда `rustoffice`.

mod command;
mod help;
mod output;
mod request;

use std::process::ExitCode;

fn main() -> ExitCode {
    let arguments = std::env::args_os().skip(1);
    ExitCode::from(command::run(arguments))
}
