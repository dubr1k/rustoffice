//! Выбор навыка по обычной просьбе. Для вывода описаний модель не нужна.

mod benchmark;
mod catalog;
mod protocol;

use protocol::Mode;
use std::num::NonZeroU16;
use std::process::ExitCode;

fn main() -> ExitCode {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args == ["--catalog"] {
        return status(catalog::write(std::io::stdout().lock()).map(|()| true));
    }
    if args.iter().any(|arg| arg == "--catalog") {
        return usage();
    }
    let (port, model, mode, cases) = match args.as_slice() {
        [port, model] => (port, model, Mode::Schema, benchmark::CASES),
        [port, model, flag] if flag == "--plain" => (port, model, Mode::Plain, benchmark::CASES),
        [port, model, flag] if flag == "--extra" => (port, model, Mode::Schema, benchmark::EXTRA),
        _ => return usage(),
    };
    let Ok(port) = port.parse::<NonZeroU16>() else {
        return usage();
    };
    if model.trim().is_empty() {
        return usage();
    }
    status(benchmark::run(port, model, mode, cases))
}

fn status(result: Result<bool, String>) -> ExitCode {
    match result {
        Ok(true) => ExitCode::SUCCESS,
        Ok(false) => ExitCode::FAILURE,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

fn usage() -> ExitCode {
    eprintln!("selection --catalog (описания без подключения к модели)");
    eprintln!("selection ПОРТ МОДЕЛЬ [--plain | --extra] (только 127.0.0.1)");
    ExitCode::from(2)
}
