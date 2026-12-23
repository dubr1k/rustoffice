//! Месячный отчёт по готовому пакету `changes.json`.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use ro_agent_access::{Access, Call, Engine, Request, Settings};
use ro_codecs::Limits;
use ro_i18n::{Language, Localize};
use ro_tasks::Cancel;
use serde_json::Value;

use crate::{Outcome, Run, Sample};

const FILES: [&str; 5] = [
    "book.xlsx",
    "report.docx",
    "deck.pptx",
    "plan.md",
    "invoice.pdf",
];
static COUNTER: AtomicUsize = AtomicUsize::new(0);

/// Временная копия комплекта.
struct Kit(PathBuf);

impl Kit {
    fn new(source: &Path) -> std::io::Result<Self> {
        let number = COUNTER.fetch_add(1, Ordering::Relaxed);
        let name = format!("ro-compat-{}-{number}", std::process::id());
        let folder = std::env::temp_dir().join(name);
        for part in ["out", "state"] {
            fs::create_dir_all(folder.join(part))?;
        }
        let kit = Self(fs::canonicalize(folder)?);
        for file in FILES.iter().chain(&["changes.json"]) {
            fs::copy(source.join(file), kit.0.join(file))?;
        }
        Ok(kit)
    }

    fn run(&self, language: Language) -> Result<Value, String> {
        let text = |error: &dyn std::fmt::Display| error.to_string();
        let request = fs::read(self.0.join("changes.json")).map_err(|error| text(&error))?;
        let request = serde_json::from_slice(&request).map_err(|error| text(&error))?;
        let access = Access::limited(std::slice::from_ref(&self.0), &[self.0.join("out")]);
        let settings = Settings {
            access: access.map_err(|error| error.localize(language))?,
            state: Some(self.0.join("state")),
            language,
            limits: Limits::default(),
            passwords: Vec::new(),
            window: None,
        };
        let engine = Engine::new(settings).map_err(|error| error.localize(language))?;
        let request = Request::parse("batch", request).map_err(|error| error.localize(language))?;
        let call = Call {
            cancel: &Cancel::new(),
            report: &|_| {},
        };
        let response = engine.run(&request, &call);
        let response = response.map_err(|error| error.localize(language))?;
        serde_json::to_value(response).map_err(|error| text(&error))
    }
}

impl Drop for Kit {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub fn ag01(folder: &Path) -> Result<Run, String> {
    let mut check = Outcome::default();
    let mut copies = Vec::new();
    for language in Language::ALL {
        let tag = language.tag();
        let source = folder.join("monthly-report").join(tag);
        let kit = Kit::new(&source).map_err(|error| error.to_string())?;
        let answer = kit.run(language)?;
        check.equal(
            &format!("{tag}: пакет выполнен"),
            answer["ok"].as_bool(),
            Some(true),
        );
        let out = kit.0.join("out");
        let open = |file: &str| Sample::open_in(&out, file, language);
        let totals = language.pick("Итоги", "Totals");
        let expected = [
            ("book.xlsx", format!("{totals}!B1"), "50"),
            ("book.xlsx", format!("{totals}!B2"), "60"),
            (
                "report.docx",
                "p2".to_owned(),
                language.pick(
                    "Итог месяца составил 50 рублей.",
                    "The monthly total is 50 roubles.",
                ),
            ),
            ("report.docx", "p6".to_owned(), "4"),
            (
                "deck.pptx",
                "#1/title".to_owned(),
                language.pick("Итог месяца: 50", "Monthly total: 50"),
            ),
            (
                "plan.md",
                "9".to_owned(),
                language.pick("| Итог месяца | 50 |", "| Monthly total | 50 |"),
            ),
            (
                "plan.md",
                "4".to_owned(),
                language.pick("- [x] Сверить отчёт", "- [x] Check the report"),
            ),
            (
                "invoice.pdf",
                "a1".to_owned(),
                language.pick("Количество сверено", "The quantity is checked"),
            ),
        ];
        for (file, at, text) in expected {
            let name = format!("{tag}: {file} {at}");
            check.equal(&name, open(file)?.text(&at)?, text.to_owned());
        }
        let invoice = open("invoice.pdf")?;
        for (field, value) in [
            ("author", serde_json::json!("RustOffice")),
            ("shape", serde_json::json!("highlight")),
            ("rect", serde_json::json!([72.0, 180.0, 120.0, 22.0])),
        ] {
            check.equal(
                &format!("{tag}: invoice.pdf a1 {field}"),
                invoice.detail("a1", field)?,
                Some(value),
            );
        }
        let is_same =
            |file: &&str| fs::read(source.join(file)).ok() == fs::read(kit.0.join(file)).ok();
        check.holds(&format!("{tag}: исходники целы"), FILES.iter().all(is_same));
        let before = FILES.map(|file| fs::read(out.join(file)).ok());
        let again = kit.run(language)?;
        check.equal(
            &format!("{tag}: повтор принят"),
            again["ok"].as_bool(),
            Some(true),
        );
        let after = FILES.map(|file| fs::read(out.join(file)).ok());
        check.holds(&format!("{tag}: повтор ничего не изменил"), before == after);
        for file in &FILES[..3] {
            copies.push(open(file)?);
        }
    }
    Ok(Run {
        outcome: check,
        copies,
    })
}
