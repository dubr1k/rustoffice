//! Один и тот же список для запроса к локальной модели и для вывода в терминал.

use ro_skills_check::{Skill, read};
use std::io::Write;
use std::path::Path;

const NAMES: [&str; 6] = [
    "rustoffice-markdown",
    "rustoffice-pdf",
    "rustoffice-report",
    "rustoffice-sheets",
    "rustoffice-slides",
    "rustoffice-writer",
];

pub fn skills() -> Result<Vec<Skill>, String> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../skills");
    read(&root).map_err(|error| error.to_string())
}

/// Берём только комплект поставки. Проверяем его целиком до первого вывода
/// или запроса, чтобы случайно не подмешать инструкции из соседнего каталога.
pub fn entries(skills: &[Skill]) -> Result<Vec<(&str, &str)>, String> {
    if skills.len() != NAMES.len() {
        return Err(format!(
            "Ожидалось {} навыков RustOffice, найдено {}",
            NAMES.len(),
            skills.len()
        ));
    }
    let mut list = Vec::with_capacity(NAMES.len());
    for (skill, expected) in skills.iter().zip(NAMES) {
        if skill.name() != expected || skill.field("name") != Some(expected) {
            return Err(format!("Проверьте папку и имя навыка {expected}"));
        }
        let text = skill.field("description").unwrap_or_default();
        if text.trim().is_empty()
            || text.chars().count() > 1024
            || text
                .chars()
                .any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}'))
        {
            return Err(format!("Проверьте описание навыка {expected}"));
        }
        list.push((expected, text));
    }
    Ok(list)
}

pub fn write(mut out: impl Write) -> Result<(), String> {
    let skills = skills()?;
    let mut text = String::from("Available RustOffice skills:\n");
    for (name, description) in entries(&skills)? {
        text.push_str(&format!("- {name}: {description}\n"));
    }
    out.write_all(text.as_bytes())
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_shipped_names_and_descriptions_are_printed() {
        let mut output = Vec::new();
        write(&mut output).unwrap();
        let text = String::from_utf8(output).unwrap();
        let mut lines = text.lines();
        assert_eq!(lines.next(), Some("Available RustOffice skills:"));
        for skill in skills().unwrap() {
            let name = skill.name();
            let description = skill.field("description").unwrap();
            assert_eq!(lines.next().unwrap(), format!("- {name}: {description}"));
        }
        assert!(lines.next().is_none());
    }

    #[test]
    fn rejects_incomplete_duplicate_or_unrelated_skill_sets() {
        let mut skills = skills().unwrap();
        assert!(entries(&skills[1..]).is_err());
        assert!(entries(&[]).is_err());
        let existing = skills[0].name();
        for name in [&existing, "rustoffice-other"] {
            skills[1].folder.set_file_name(name);
            set_field(&mut skills[1], "name", name);
            assert!(entries(&skills).is_err());
        }
    }

    #[test]
    fn rejects_a_missing_or_multiline_description() {
        let mut list = skills().unwrap();
        for invalid in [
            "",
            "  ",
            "label\n- another: label",
            "label\u{2028}label",
            &"я".repeat(1025),
        ] {
            set_field(&mut list[2], "description", invalid);
            assert!(entries(&list).is_err(), "{invalid:?}");
        }
        list[2].fields.retain(|(key, _)| key != "description");
        assert!(entries(&list).is_err());
    }

    fn set_field(skill: &mut Skill, key: &str, content: &str) {
        let field = skill.fields.iter_mut().find(|f| f.0 == key).unwrap();
        field.1 = content.to_owned();
    }
}
