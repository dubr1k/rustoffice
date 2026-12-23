//! Порядок источников и то, что печатают ссылки на них.

use std::collections::HashMap;

use ro_latex::bibliography::Entry;

use super::{Look, Mark, Style, entry};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Sorting {
    /// По фамилиям, годам и названиям.
    #[default]
    Names,
    /// По порядку ссылок в тексте.
    Cited,
}

/// Источники списка по порядку вместе с их метками.
pub(super) fn chosen(
    mut entries: HashMap<String, Entry>,
    cited: &[String],
    takes_all: bool,
    style: Style,
) -> Vec<(Entry, Mark)> {
    let mut chosen: Vec<Entry> = cited.iter().filter_map(|key| entries.remove(key)).collect();
    if takes_all {
        let mut rest: Vec<Entry> = entries.into_values().collect();
        // Порядок записей файла: у таблицы ключей своего порядка нет.
        rest.sort_by_key(|own| own.place.start);
        chosen.extend(rest);
    }
    if style.sorting == Sorting::Names || style.look == Look::Year {
        chosen.sort_by_cached_key(key);
    }
    let mut marks: Vec<Mark> = chosen.iter().map(mark).collect();
    match style.look {
        Look::Number => {
            for (index, mark) in marks.iter_mut().enumerate() {
                mark.label = (index + 1).to_string();
            }
        }
        Look::Label => {
            for (own, mark) in chosen.iter().zip(&mut marks) {
                mark.label = label(own);
            }
            tell_apart(&mut marks, |own| own.label.clone(), |own| &mut own.label);
        }
        Look::Year => tell_apart(
            &mut marks,
            |own| format!("{} {}", own.authors, own.year),
            |own| &mut own.year,
        ),
    }
    chosen.into_iter().zip(marks).collect()
}

/// Буквы и цифры без разметки: по ним сравнивают.
fn bare(text: &str) -> String {
    let mut output = String::new();
    let mut is_command = false;
    for symbol in text.chars() {
        is_command = symbol == '\\' || is_command && symbol.is_ascii_alphabetic();
        if !is_command && (symbol.is_alphanumeric() || symbol == ' ') {
            output.extend(symbol.to_lowercase());
        }
    }
    // Ё стоит рядом с Е.
    output.replace('ё', "е")
}

fn key(own: &Entry) -> (bool, String, String, String) {
    let names = entry::authors(own);
    let names = names.all.iter().map(|own| {
        let last = own.family();
        format!("{last} {}", own.first)
    });
    let names = names.collect::<Vec<_>>().join(" ");
    let title = own.field("title").unwrap_or_default();
    let names = match (own.field("key"), names.is_empty()) {
        (Some(key), true) => key.to_owned(),
        (None, true) => title.to_owned(),
        _ => names,
    };
    // Источники на русском стоят перед остальными, как принято в ГОСТ.
    let is_foreign = !entry::is_russian(own);
    (is_foreign, bare(&names), entry::year(own), bare(title))
}

fn mark(own: &Entry) -> Mark {
    let names = entry::authors(own);
    let is_russian = entry::is_russian(own);
    let families: Vec<String> = names.all.iter().map(super::names::Name::family).collect();
    let more = if is_russian { "и~др." } else { "et~al." };
    let and = if is_russian { "и" } else { "and" };
    let authors = match families.as_slice() {
        [] => own.field("title").unwrap_or_default().to_owned(),
        [one] if names.has_more => format!("{one} {more}"),
        [one] => one.clone(),
        [one, two] if !names.has_more => format!("{one} {and} {two}"),
        [first, ..] => format!("{first} {more}"),
    };
    let year = entry::year(own);
    Mark {
        label: String::new(),
        authors: match families.is_empty() {
            true => entry::clean(&authors),
            false => authors,
        },
        year: if year.is_empty() {
            "?".to_owned()
        } else {
            year
        },
        title: entry::clean(own.field("title").unwrap_or_default()),
    }
}

/// Метка стиля `alpha`: три буквы одного автора или первые буквы нескольких.
fn label(own: &Entry) -> String {
    let names = entry::authors(own);
    let letters = |text: &str, count: usize| -> String {
        let letters = text.chars().filter(|own| own.is_alphanumeric());
        letters.take(count).collect()
    };
    let start = match names.all.as_slice() {
        [] => letters(own.field("key").unwrap_or(&own.key), 3),
        [one] => letters(&one.last, 3),
        many => {
            let firsts = many.iter().take(if many.len() > 4 { 3 } else { 4 });
            let firsts: String = firsts.map(|own| letters(&own.last, 1)).collect();
            match many.len() > 4 || names.has_more {
                true => format!("{firsts}+"),
                false => firsts,
            }
        }
    };
    let year = entry::year(own);
    let short: String = year
        .chars()
        .skip(year.chars().count().saturating_sub(2))
        .collect();
    format!("{start}{short}")
}

/// Одинаковым меткам добавляет буквы: `2020a`, `2020b`.
fn tell_apart(
    marks: &mut [Mark],
    name: impl Fn(&Mark) -> String,
    part: impl Fn(&mut Mark) -> &mut String,
) {
    let mut counts: HashMap<String, usize> = HashMap::new();
    for mark in marks.iter() {
        *counts.entry(name(mark)).or_default() += 1;
    }
    let mut seen: HashMap<String, usize> = HashMap::new();
    for mark in marks {
        let own = name(mark);
        if counts.get(&own).is_some_and(|count| *count > 1) {
            let index = seen.entry(own).or_default();
            *index += 1;
            let letter = crate::count::Digits::LowerLetter.write(*index as i64);
            part(mark).push_str(&letter);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entries() -> HashMap<String, Entry> {
        let text = "@book{b, author={Smith, A.}, title={Two}, year=2001}\n\
                    @book{a, author={Smith, A.}, title={One}, year=2001}\n\
                    @book{c, author={Adams, B. and Brown, C.}, title={Three}, year=1999}";
        let read = ro_latex::bibliography::read(text).entries.into_iter();
        read.map(|own| (own.key.clone(), own)).collect()
    }

    fn keys(chosen: &[(Entry, Mark)]) -> Vec<&str> {
        chosen.iter().map(|(own, _)| own.key.as_str()).collect()
    }

    #[test]
    fn sources_are_sorted_or_follow_the_text() {
        let cited: Vec<String> = ["b", "c", "a"].map(String::from).to_vec();
        let sorted = chosen(entries(), &cited, false, Style::default());
        assert_eq!(keys(&sorted), ["c", "a", "b"]);
        assert_eq!(sorted[0].1.label, "1");
        let style = Style {
            sorting: Sorting::Cited,
            ..Style::default()
        };
        assert_eq!(
            keys(&chosen(entries(), &cited, false, style)),
            ["b", "c", "a"]
        );
        assert_eq!(keys(&chosen(entries(), &[], true, style)), ["b", "a", "c"]);
    }

    #[test]
    fn same_years_get_letters() {
        let style = Style {
            look: Look::Year,
            ..Style::default()
        };
        let own = chosen(entries(), &[], true, style);
        let years: Vec<&str> = own.iter().map(|(_, own)| own.year.as_str()).collect();
        assert_eq!(years, ["1999", "2001a", "2001b"]);
        assert_eq!(own[0].1.authors, "Adams and Brown");
        let style = Style {
            look: Look::Label,
            ..Style::default()
        };
        let own = chosen(entries(), &[], true, style);
        let labels: Vec<&str> = own.iter().map(|(_, own)| own.label.as_str()).collect();
        assert_eq!(labels, ["AB99", "Smi01a", "Smi01b"]);
    }
}
