//! Выполняет сценарии и печатает отчёт в Markdown.
//!
//! `cargo run -p ro-compat -- fixtures/synthetic [soffice]`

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

fn main() -> ExitCode {
    let mut arguments = std::env::args_os().skip(1).map(PathBuf::from);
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
