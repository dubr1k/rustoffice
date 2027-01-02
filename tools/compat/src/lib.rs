//! Сценарии W01–R01 и месячный отчёт на синтетических эталонах.
//!
//! Каждый сценарий открывает копию в памяти, вносит одну правку, записывает
//! файл и открывает его заново. Исходники только читаются. Проверка в
//! LibreOffice дополняет сценарии и требует установленной программы.

mod check;
mod markdown;
mod office;
pub mod parity;
mod pdf;
pub mod pivots;
mod report;
mod safety;
mod sample;
pub mod saved;
mod sheets;
mod slides;
mod writer;

use std::path::Path;

pub use check::{Check, Outcome};
pub use office::compare_in_office;
pub use sample::Sample;

/// Итог сценария и копии, которые стоит открыть в другой программе.
pub struct Run {
    pub outcome: Outcome,
    pub copies: Vec<Sample>,
}

type Scenario = fn(&Path) -> Result<Run, String>;

const SCENARIOS: [(&str, Scenario); 13] = [
    ("W01", writer::w01),
    ("W02", writer::w02),
    ("X01", sheets::x01),
    ("X02", sheets::x02),
    ("X03", sheets::x03),
    ("X04", sheets::x04),
    ("X05", sheets::x05),
    ("P01", slides::p01),
    ("M01", markdown::m01),
    ("F01", pdf::f01),
    ("A01", safety::a01),
    ("R01", safety::r01),
    ("AG01", report::ag01),
];

/// Выполняет все сценарии. Ошибка в одном не останавливает остальные.
pub fn run(samples: &Path) -> Vec<Run> {
    let run = |(id, scenario): (&'static str, Scenario)| {
        let mut run = scenario(samples).unwrap_or_else(|error| {
            let mut outcome = Outcome::default();
            outcome.fail("сценарий выполнен", error);
            Run {
                outcome,
                copies: Vec::new(),
            }
        });
        run.outcome.id = id;
        run
    };
    SCENARIOS.into_iter().map(run).collect()
}
