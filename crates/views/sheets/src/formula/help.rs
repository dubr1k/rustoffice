//! Пояснения к функциям. Каноническое имя, порядок аргументов и региональные
//! имена берём из реестра расчёта, а не из примеров.
use ro_calc::catalog::{self, Entry};
use ro_i18n::Language;

pub(crate) fn name(e: &'static Entry, l: Language) -> &'static str {
    if l == Language::Russian && !e.russian.is_empty() {
        e.russian
    } else {
        e.name
    }
}

pub(crate) fn category(key: &str, l: Language) -> &'static str {
    let (ru, en) = match key {
        "math" => ("Математика", "Math"),
        "logical" => ("Логика", "Logic"),
        "statistical" => ("Статистика", "Statistics"),
        "lookup" => ("Поиск и ссылки", "Lookup"),
        "text" => ("Текст", "Text"),
        "date" => ("Дата и время", "Date and time"),
        "financial" => ("Финансы", "Finance"),
        "engineering" => ("Инженерные", "Engineering"),
        "information" => ("Сведения", "Information"),
        "database" => ("Базы данных", "Database"),
        "compatibility" => ("Совместимость", "Compatibility"),
        "web" => ("Веб", "Web"),
        "cube" => ("Кубы", "Cubes"),
        "addin" => ("Надстройки", "Add-ins"),
        _ => ("Все функции", "All functions"),
    };
    l.pick(ru, en)
}

use std::{collections::HashMap, sync::LazyLock};

struct Guide {
    ru: &'static str,
    en: &'static str,
    example: Option<&'static str>,
}

// Имя из каталога, русское и английское пояснения, необязательный пример
// со скобками. В строковых константах примеров запятых нет.
static GUIDES: LazyLock<HashMap<&str, Guide>> = LazyLock::new(|| {
    include_str!("descriptions.tsv")
        .lines()
        .filter_map(|line| {
            let mut fields = line.split('\t');
            Some((
                fields.next()?,
                Guide {
                    ru: fields.next()?,
                    en: fields.next()?,
                    example: fields.next(),
                },
            ))
        })
        .collect()
});

static ARGUMENTS: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    include_str!("arguments.tsv")
        .lines()
        .filter_map(|line| line.split_once('\t'))
        .collect()
});

pub(crate) fn about(e: &Entry, l: Language) -> &'static str {
    if let Some(gap) = catalog::gap(e.name) {
        return gap.get(l);
    }
    GUIDES
        .get(e.name)
        .map_or_else(|| category(e.category, l), |g| l.pick(g.ru, g.en))
}

pub(crate) fn example(e: &'static Entry, l: Language) -> Option<String> {
    let args = GUIDES.get(e.name)?.example?;
    Some(format!(
        "={}{}",
        name(e, l),
        args.replace(',', l.pick(";", ","))
    ))
}

pub(crate) fn arguments(e: &Entry, l: Language) -> Vec<String> {
    let Some((_, tail)) = e.syntax.split_once('(') else {
        return vec![];
    };
    let raw = tail.trim_end_matches(')');
    if raw.is_empty() {
        return vec![];
    }
    raw.split(',')
        .map(|arg| {
            let arg = arg.trim();
            if l == Language::English {
                return arg.to_string();
            }
            let key = arg.trim_matches(['[', ']']);
            let stem = key.trim_end_matches(|c: char| c.is_ascii_digit());
            let Some(word) = ARGUMENTS.get(stem) else {
                return arg.to_owned();
            };
            let number = &key[stem.len()..];
            let label = if number.is_empty() {
                word.to_string()
            } else {
                format!("{word} {number}")
            };
            arg.replacen(key, &label, 1)
        })
        .collect()
}
pub(crate) fn signature(e: &'static Entry, l: Language) -> String {
    format!(
        "{}({})",
        name(e, l),
        arguments(e, l).join(l.pick("; ", ", "))
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn catalog_has_bilingual_help_or_an_explanation_of_the_limit() {
        for e in catalog::entries() {
            assert_eq!(
                GUIDES.contains_key(e.name),
                catalog::gap(e.name).is_none(),
                "{}",
                e.name
            );
            for l in [Language::Russian, Language::English] {
                assert!(!about(e, l).is_empty());
                assert!(signature(e, l).starts_with(name(e, l)));
                if let Some(sample) = example(e, l) {
                    assert!(
                        sample.starts_with(&format!("={}(", name(e, l))) && sample.ends_with(')')
                    );
                }
            }
        }
        let sum = catalog::find("SUM").unwrap();
        assert!(signature(sum, Language::Russian).contains("число 1"));
    }
}
