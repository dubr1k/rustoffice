//! Измерения RustOffice: `cargo run --release -p ro-bench -- window`.

mod cpu;
mod cycles;
mod files;
mod marker;
mod measure;
mod motion;
mod phases;
mod run;
mod script;
mod steps;
mod window;

use std::process::ExitCode;

fn main() -> ExitCode {
    run::run(std::time::Instant::now())
}
