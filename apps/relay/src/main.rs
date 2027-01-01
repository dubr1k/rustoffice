//! Отдельная служба RustOffice Relay для собственного сервера.

mod command;
mod config;
mod daemon;
mod language;
mod probe;
mod service;
mod storage;
mod tui;

use std::io::{self, Write};
use std::process::ExitCode;

fn main() -> ExitCode {
    match command::run(std::env::args_os().skip(1)) {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            let _ = writeln!(io::stderr(), "rustoffice-relay: {error}");
            ExitCode::FAILURE
        }
    }
}
