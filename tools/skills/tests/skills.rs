//! Шесть навыков: правила Agent Skills, два языка и выполняемые примеры.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use ro_agent_access::{Access, Call, Engine, Failure, Request, Settings, tools};
use ro_codecs::Limits;
use ro_commands::{ErrorCode, operations};
use ro_i18n::Language;
use ro_skills_check::{Skill, examples, read, terms};
use ro_storage::Fingerprint;
use ro_tasks::Cancel;
use serde_json::Value;

const ROOT: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../..");

fn skills() -> Vec<Skill> {
    read(&Path::new(ROOT).join("skills")).unwrap()
}

fn text(skill: &Skill, language: Language) -> &str {
    match language {
        Language::Russian => &skill.russian,
        Language::English => &skill.english,
    }
}

#[test]
fn metadata_follows_the_specification() {
    let names: Vec<String> = skills().iter().map(Skill::name).collect();
    let expected = ["markdown", "pdf", "report", "sheets", "slides", "writer"];
    assert_eq!(names, expected.map(|name| format!("rustoffice-{name}")));
    for skill in skills() {
        let name = skill.name();
        assert_eq!(skill.field("name"), Some(name.as_str()));
        let known = ["name", "description", "compatibility", "metadata"];
        assert!(
            skill
                .fields
                .iter()
                .all(|(field, _)| known.contains(&field.as_str()))
        );
        let description = skill.field("description").unwrap().chars().count();
        assert!((1..=1024).contains(&description), "{name}: {description}");
        let compatibility = skill.field("compatibility").unwrap().chars().count();
        assert!(
            (1..=500).contains(&compatibility),
            "{name}: {compatibility}"
        );
        // Инструкция целиком попадает в контекст агента.
        assert!(
            skill.english.len() < 5000,
            "{name}: {}",
            skill.english.len()
        );
    }
}

/// На Mac в Claude Code 2.1.353 из длинного списка пропали описания
/// двух последних навыков. При 1600 символах все шесть были видны.
/// Тест следит за длиной нашего набора в этом представлении.
#[test]
fn discovery_list_fits_the_tested_budget_in_both_languages() {
    let mut list = String::new();
    for skill in skills() {
        let name = skill.name();
        let description = skill.field("description").unwrap();
        assert!(
            description.contains(|c: char| c.is_ascii_alphabetic()),
            "{name}"
        );
        assert!(
            description.contains(|c| matches!(c, 'А'..='я' | 'ё' | 'Ё')),
            "{name}"
        );
        list.push_str(&format!("- {name}: {description}\n"));
    }
    let size = list.encode_utf16().count();
    assert!(size <= 1600, "{size}");
}

/// Навык называет только существующие операции, команды и поля.
#[test]
fn both_languages_use_the_same_contract() {
    let mut known: BTreeSet<String> = operations().iter().map(|info| info.name.into()).collect();
    known.extend(tools().iter().map(|tool| tool.name.to_owned()));
    for skill in skills() {
        let name = skill.name();
        let used = Language::ALL.map(|language| -> BTreeSet<&str> {
            let all = terms(text(&skill, language)).into_iter();
            all.filter(|term| known.contains(*term)).collect()
        });
        assert_eq!(used[0], used[1], "{name}");
        let shown = Language::ALL.map(|language| examples(text(&skill, language)).len());
        assert_eq!(shown, [1, 1], "{name}");
    }
}

/// Общая часть у навыков одинакова: её правят сразу во всех шести.
#[test]
fn shared_rules_are_identical() {
    for language in Language::ALL {
        let rules: BTreeSet<String> = skills()
            .iter()
            .map(|skill| {
                let parts: Vec<&str> = text(skill, language).split("\n## ").collect();
                parts[1..3].join("\n")
            })
            .collect();
        assert_eq!(rules.len(), 1);
    }
}

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(folder: &Path, tool: &str, request: Value) -> Result<Value, Failure> {
    let access = Access::limited(&[folder.to_owned()], &[folder.join("out")]).unwrap();
    let settings = Settings {
        access,
        state: Some(folder.join("state")),
        language: Language::English,
        limits: Limits::default(),
        passwords: Vec::new(),
        window: None,
    };
    let engine = Engine::new(settings).unwrap();
    let request = Request::parse(tool, request)?;
    let call = Call {
        cancel: &Cancel::new(),
        report: &|_| {},
    };
    let response = engine.run(&request, &call)?;
    Ok(serde_json::to_value(response).unwrap())
}

fn missing_ocr(request: &Value) -> bool {
    let Some(edits) = request["edits"].as_array() else {
        return false;
    };
    let Some(ocr) = edits.iter().find(|edit| edit["op"] == "recognize") else {
        return false;
    };
    let engine = match ro_ocr::Engine::find() {
        Ok(engine) => engine,
        Err(ro_ocr::OcrError::NotInstalled) => return true,
        Err(error) => panic!("{error}"),
    };
    let wanted = ocr["languages"]
        .as_str()
        .unwrap_or(ro_ocr::DEFAULT_LANGUAGES);
    let installed = engine.languages().unwrap();
    wanted
        .split('+')
        .any(|lang| !installed.iter().any(|it| it == lang))
}

/// Подставляет ревизию файла, как это делает агент после `inspect`.
fn fill_revision(folder: &Path, item: &mut Value) {
    if let Some(path) = item["path"].as_str() {
        let bytes = fs::read(folder.join(path)).unwrap();
        assert_eq!(item["revision"], "REVISION");
        item["revision"] = Fingerprint::of(&bytes).to_string().into();
    }
}

/// Пример каждого навыка выполняется на месячном отчёте без изменений.
#[test]
fn examples_work_on_the_monthly_report() {
    let mut keys = BTreeSet::new();
    for language in Language::ALL {
        for skill in skills() {
            let name = format!("{}-{}", skill.name(), language.tag());
            let folder = format!("ro-skills-{}-{name}", std::process::id());
            let folder = Folder(std::env::temp_dir().join(folder));
            for part in ["out", "state"] {
                fs::create_dir_all(folder.0.join(part)).unwrap();
            }
            let samples = format!(
                "{ROOT}/fixtures/synthetic/monthly-report/{}",
                language.tag()
            );
            for file in fs::read_dir(samples).unwrap().flatten() {
                fs::copy(file.path(), folder.0.join(file.file_name())).unwrap();
            }
            let code = examples(text(&skill, language))[0];
            let mut request: Value = serde_json::from_str(code).unwrap();
            assert_eq!(request["language"], language.tag());
            let is_batch = request.get("items").is_some();
            let items = request["items"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_else(|| std::slice::from_ref(&request));
            for item in items {
                let key = item["key"].as_str().unwrap();
                assert!(keys.insert(key.to_owned()), "{name}: повтор ключа {key}");
            }
            match request.get_mut("items").and_then(Value::as_array_mut) {
                Some(items) => items
                    .iter_mut()
                    .for_each(|item| fill_revision(&folder.0, item)),
                None => fill_revision(&folder.0, &mut request),
            }
            let tool = if is_batch { "batch" } else { "apply" };
            let result = run(&folder.0, tool, request.clone());
            if missing_ocr(&request) {
                assert_eq!(result.unwrap_err().code, ErrorCode::Unsupported, "{name}");
                assert_eq!(fs::read_dir(folder.0.join("out")).unwrap().count(), 0);
                eprintln!("{name}: проверен отказ без Tesseract или нужного языка");
                continue;
            }
            let answer = result.unwrap_or_else(|error| panic!("{name}: {error}"));
            assert!(!is_batch || answer["ok"] == true, "{name}: {answer}");
            let again = run(&folder.0, tool, request).unwrap();
            assert!(again.to_string().contains("\"repeated\":true"), "{name}");
        }
    }
}

/// Инструкции по подключению различаются только языком: команды, настройки и
/// число разделов одинаковы, а JSON разбирается.
#[test]
fn connection_guides_show_the_same_commands() {
    let [english, russian] = ["README.md", "README.ru.md"]
        .map(|name| fs::read_to_string(Path::new(ROOT).join("skills").join(name)).unwrap());
    let blocks = |text: &str| -> Vec<String> {
        let blocks = text.split("```").skip(1).step_by(2);
        blocks
            .map(|block| block.replace("\"--lang\", \"ru\"", "\"--lang\", \"en\""))
            .collect()
    };
    assert_eq!(blocks(&english), blocks(&russian));
    let sections = |text: &str| text.matches("\n## ").count();
    assert_eq!(sections(&english), sections(&russian));
    for example in examples(&english) {
        serde_json::from_str::<Value>(example).unwrap();
    }
}
