//! Чтение навыков из папки `skills`.
//!
//! Навык — это инструкция, поэтому проверяется то, что можно проверить без
//! модели: правила Agent Skills, соответствие перевода и примеры.

use std::fs;
use std::path::{Path, PathBuf};

pub struct Skill {
    pub folder: PathBuf,
    /// Поля верхнего уровня из заголовка файла.
    pub fields: Vec<(String, String)>,
    pub english: String,
    pub russian: String,
}

impl Skill {
    pub fn name(&self) -> String {
        let name = self.folder.file_name().unwrap_or_default();
        name.to_string_lossy().into_owned()
    }

    pub fn field(&self, name: &str) -> Option<&str> {
        let found = self.fields.iter().find(|(known, _)| known == name);
        found.map(|(_, value)| value.as_str())
    }
}

/// Читает все навыки папки по порядку имён.
pub fn read(folder: &Path) -> std::io::Result<Vec<Skill>> {
    let mut folders: Vec<PathBuf> = fs::read_dir(folder)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.is_dir())
        .collect();
    folders.sort();
    folders.into_iter().map(read_one).collect()
}

fn read_one(folder: PathBuf) -> std::io::Result<Skill> {
    let text = fs::read_to_string(folder.join("SKILL.md"))?;
    let (head, body) = text
        .strip_prefix("---\n")
        .and_then(|text| text.split_once("\n---\n"))
        .unwrap_or_default();
    Ok(Skill {
        fields: fields(head),
        english: body.to_owned(),
        russian: fs::read_to_string(folder.join("references/ru.md"))?,
        folder,
    })
}

/// Разбирает простой YAML: поля верхнего уровня и строки с отступом под ними.
fn fields(head: &str) -> Vec<(String, String)> {
    let mut output: Vec<(String, String)> = Vec::new();
    for line in head.lines() {
        match (line.strip_prefix("  "), output.last_mut()) {
            (Some(rest), Some((_, value))) => {
                if !value.is_empty() {
                    value.push(' ');
                }
                value.push_str(rest.trim());
            }
            _ => {
                let (name, value) = line.split_once(':').unwrap_or((line, ""));
                let value = value.trim().trim_start_matches(">-");
                output.push((name.to_owned(), value.to_owned()));
            }
        }
    }
    output
}

/// Блоки кода с примерами запросов.
pub fn examples(text: &str) -> Vec<&str> {
    let blocks = text.split("```json\n").skip(1);
    blocks
        .filter_map(|block| block.split_once("\n```"))
        .map(|(code, _)| code)
        .collect()
}

/// Имена команд, операций и полей: всё, что стоит в обратных кавычках.
pub fn terms(text: &str) -> Vec<&str> {
    let prose = text.split("```").step_by(2);
    prose
        .flat_map(|part| part.split('`').skip(1).step_by(2))
        .collect()
}
