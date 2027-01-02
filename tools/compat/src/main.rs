//! Выполняет сценарии и печатает отчёт в Markdown.
//!
//! `cargo run -p ro-compat -- fixtures/synthetic [soffice]`
//!
//! Сверка формул с Excel:
//! `cargo run --release -p ro-compat -- parity make сверка.xlsx`, затем пересчитать
//! и сохранить книгу в Excel и выполнить `… -- parity check сверка.xlsx расхождения.tsv`.

use std::path::PathBuf;
use std::process::ExitCode;

use ro_compat::{Outcome, compare_in_office, run};

fn print(outcome: &Outcome) {
    for check in &outcome.checks {
        let mark = if check.failure.is_none() {
            "да"
        } else {
            "НЕТ"
        };
        let failure = check.failure.as_deref().unwrap_or_default();
        println!("| {} | {} | {mark} | {failure} |", outcome.id, check.name);
    }
    for skipped in &outcome.skipped {
        println!("| {} | {skipped} | не проверено | |", outcome.id);
    }
}

fn parity(arguments: &[PathBuf]) -> Result<ExitCode, String> {
    let failed = |error: std::io::Error| error.to_string();
    match arguments {
        [mode, path] if mode.as_os_str() == "make" => {
            let (bytes, count, functions) = ro_compat::parity::make()?;
            std::fs::write(path, bytes).map_err(failed)?;
            println!(
                "Проверок: {count}, функций: {functions}. {}",
                path.display()
            );
            Ok(ExitCode::SUCCESS)
        }
        [mode, path, rest @ ..] if mode.as_os_str() == "check" => {
            let bytes = std::fs::read(path).map_err(failed)?;
            let (text, table) = ro_compat::parity::check(bytes)?;
            print!("{text}");
            if let Some(path) = rest.first() {
                std::fs::write(path, &table).map_err(failed)?;
            }
            let is_same = table.lines().count() == 1;
            Ok(if is_same {
                ExitCode::SUCCESS
            } else {
                ExitCode::FAILURE
            })
        }
        _ => Err("parity make <книга> или parity check <книга> [расхождения.tsv]".to_owned()),
    }
}

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from).peekable();
    if arguments
        .next_if(|own| own.as_os_str() == "parity")
        .is_some()
    {
        let arguments: Vec<PathBuf> = arguments.collect();
        return parity(&arguments).unwrap_or_else(|error| {
            eprintln!("{error}");
            ExitCode::from(2)
        });
    }
    let Some(samples) = arguments.next() else {
        eprintln!("ro-compat <папка эталонов> [программа LibreOffice]");
        return ExitCode::from(2);
    };
    let office = arguments.next();
    println!("| Сценарий | Условие | Выполнено | Отличие |\n|---|---|---|---|");
    let runs = run(&samples);
    let mut is_passed = true;
    for run in &runs {
        print(&run.outcome);
        is_passed &= run.outcome.is_passed();
    }
    if let Some(program) = office {
        let work = std::env::temp_dir().join(format!("ro-office-{}", std::process::id()));
        for run in &runs {
            let mut outcome = compare_in_office(&program, &work, run.outcome.id, &run.copies);
            outcome.id = "LibreOffice";
            print(&outcome);
            is_passed &= outcome.is_passed();
        }
        let _ = std::fs::remove_dir_all(work);
    }
    if is_passed {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
