//! Разбор команды и порядок прогонов.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::Instant;

use ro_documents::DocumentKind;
use ro_fixtures::load;

use crate::{cpu, files, window};

const HELP: &str = "ro-bench files    открытие, правка, запись и OCR без окна
ro-bench cpu      подготовка кадра без вывода на экран
ro-bench five     пять вкладок без LaTeX
ro-bench motion   пять вкладок с настройками окна, бюджет 120 Гц
ro-bench latency  прокрутка и масштаб с метками кадров для внешнего измерителя
ro-bench cycles   RUSTOFFICE_BENCH_CYCLES (по умолчанию 20), столбцы: завершено, вкладок, RSS и пик в МиБ
ro-bench window   настоящее окно: ввод, прокрутка, вкладки, память и простой";

const HEADER: &str = "| Редактор | Вкладок | Окно / документ, мс | Ввод p50 / p95 / макс, мс | Правок | Прокрутка p50 / p95 / макс, мс | Кадров дольше 16,7 мс | Память после открытия / пик, МиБ | Простой за 5 с: кадров, мс ЦП |
|---|---|---|---|---|---|---|---|---|";

/// Какие вкладки открыть и какие редакторы измерить.
pub struct Plan {
    pub folder: PathBuf,
    pub files: Vec<PathBuf>,
    pub kinds: Vec<DocumentKind>,
    pub started: Instant,
}

pub fn run(started: Instant) -> ExitCode {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
    match arguments[..] {
        ["files"] => files::run(),
        [surface @ ("cpu" | "window" | "five" | "motion" | "latency" | "cycles")] => {
            return all(surface);
        }
        // Каждый прогон идёт в своём процессе, иначе память не сравнить.
        ["one", surface, folder, kind] => one(surface, Path::new(folder), kind, started),
        _ => {
            eprintln!("{HELP}");
            return ExitCode::from(2);
        }
    }
    ExitCode::SUCCESS
}

fn all(surface: &str) -> ExitCode {
    let folder = std::env::temp_dir().join(format!("rustoffice-bench-{}", std::process::id()));
    fs::create_dir_all(&folder).expect("папка измерений");
    for (_, name, bytes) in load::documents() {
        fs::write(folder.join(name), bytes).expect("документ");
    }
    if surface != "cycles" {
        println!("{HEADER}");
    }
    let program = std::env::current_exe().expect("путь программы");
    let kinds = DocumentKind::ALL
        .iter()
        .filter(|_| !matches!(surface, "five" | "motion" | "latency" | "cycles"))
        .map(|kind| kind.id());
    let mut is_done = true;
    for kind in kinds.chain(["all"]) {
        let mut command = Command::new(&program);
        command.args(["one", surface]).arg(&folder).arg(kind);
        is_done &= command.status().is_ok_and(|status| status.success());
    }
    let _ = fs::remove_dir_all(&folder);
    ExitCode::from(u8::from(!is_done))
}

fn one(surface: &str, folder: &Path, kind: &str, started: Instant) {
    let wanted = DocumentKind::from_id(kind);
    let chosen = load::NAMES
        .iter()
        .filter(|(kind, _)| {
            !matches!(surface, "five" | "motion" | "latency" | "cycles")
                || *kind != DocumentKind::Latex
        })
        .filter(|(kind, _)| wanted.is_none_or(|wanted| wanted == *kind));
    let (kinds, names): (Vec<DocumentKind>, Vec<&str>) = chosen.copied().unzip();
    let plan = Plan {
        folder: folder.join(format!("state-{kind}")),
        files: names.iter().map(|name| folder.join(name)).collect(),
        kinds,
        started,
    };
    match surface {
        "window" | "five" | "motion" | "latency" | "cycles" => window::run(plan, surface),
        _ => cpu::run(plan),
    }
}
