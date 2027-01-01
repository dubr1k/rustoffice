//! Пять синтетических заданий для службы на этом компьютере.
//! Запуск через `cargo run --release -p ro-ai-local --example probe -- АДРЕС МОДЕЛЬ`.
//! Дополнительный флаг `--verify` проверяет отказ и применение повторного
//! предложения на одноразовых моделях в памяти. Пользовательские файлы не читаются.
//! Режим `--large` выполняет ту же проверку с большим объёмом данных вне выделения.

mod checks;
mod large;
mod samples;
mod verify;

use std::process::ExitCode;
use std::time::Instant;

use ro_ai_context::{Context, Provider};
use ro_ai_local::LocalService;
use ro_ai_proposals::{Proposal, prompt};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_tasks::Cancel;

const RU: Language = Language::Russian;

fn ask(
    service: &impl Provider,
    document: &OpenDocument,
    context: &Context,
    instruction: &str,
) -> Result<Proposal, String> {
    let started = Instant::now();
    let reply = service
        .ask(&prompt(context, instruction, RU), &Cancel::new())
        .map_err(|e| e.to_string())?;
    println!("ответ за {:.2} с", started.elapsed().as_secs_f32());
    let proposal = Proposal::read(document, context, &reply, RU).map_err(|e| e.to_string())?;
    println!("{}", proposal.answer);
    for change in proposal.suggestions.iter().flat_map(|s| &s.changes) {
        println!("{}: {} → {}", change.at, change.before, change.after);
    }
    Ok(proposal)
}

fn run(
    service: &impl Provider,
    mut document: OpenDocument,
    scope: Vec<String>,
    instruction: &str,
    verify: bool,
) -> Result<(), String> {
    let context = Context::of(&document, scope).map_err(|e| e.to_string())?;
    if !verify {
        ask(service, &document, &context, instruction)?;
        return Ok(());
    }
    let bytes = document.write().map_err(|e| e.to_string())?;
    let revision = document.revision();
    let first = ask(service, &document, &context, instruction)?;
    let refused = checks::answer(&first);
    drop(first);
    if revision != document.revision() || document.write().map_err(|e| e.to_string())? != bytes {
        return Err("отказ изменил документ".into());
    }
    println!("отказ сохранил исходный документ");
    let second = ask(service, &document, &context, instruction)?;
    verify::cycle(&mut document, &second, &bytes)?;
    println!("применение, отмена, повтор и открытие копии прошли");
    let accepted = checks::answer(&second);
    refused.map_err(|why| format!("первый ответ — {why}"))?;
    accepted.map_err(|why| format!("второй ответ — {why}"))?;
    println!("оба ответа прошли проверку задания");
    Ok(())
}

fn main() -> ExitCode {
    let arguments: Vec<_> = std::env::args().skip(1).collect();
    let (address, model, verify, large) = match arguments.as_slice() {
        [address, model] => (address, model, false, false),
        [address, model, flag] if flag == "--verify" => (address, model, true, false),
        [address, model, flag] if flag == "--large" => (address, model, true, true),
        _ => {
            eprintln!("probe АДРЕС МОДЕЛЬ [--verify|--large]");
            return ExitCode::from(2);
        }
    };
    let service = match LocalService::new(address, model) {
        Ok(service) => service,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    let mut result = ExitCode::SUCCESS;
    for (name, mut document, scope, instruction) in samples::samples() {
        println!("== {name}");
        if large {
            large::extend(&mut document, &scope, instruction);
        }
        if let Err(message) = run(&service, document, scope, instruction, verify) {
            eprintln!("{name}: {message}");
            result = ExitCode::FAILURE;
        }
    }
    result
}
