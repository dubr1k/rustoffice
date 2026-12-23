//! Запись по правилам APA: «Smith, J. (2020). *Title*. London: Press.»

use ro_i18n::Language;

use super::entry::dashed;
use super::{Authors, Entry, Source, SourceField, SourceKind};

/// Автор в ссылке: до двух фамилий, иначе первая и «et al.»
pub(super) fn name(authors: &Authors, language: Language) -> String {
    let last = |at: usize| authors.people[at].last.trim();
    match authors.people.len() {
        0 => authors.group.trim().to_owned(),
        1 => last(0).to_owned(),
        2 => format!("{} & {}", last(0), last(1)),
        _ => format!("{} {}", last(0), language.pick("и др.", "et al.")),
    }
}

fn names(authors: &Authors) -> String {
    let people = authors.people.iter().map(|person| {
        let parts = [person.last.trim().to_owned(), person.initials()];
        let parts = parts.into_iter().filter(|part| !part.is_empty());
        parts.collect::<Vec<_>>().join(", ")
    });
    let mut people: Vec<String> = people.collect();
    match people.pop() {
        None => authors.group.trim().to_owned(),
        Some(last) if people.is_empty() => last,
        Some(last) => format!("{}, & {last}", people.join(", ")),
    }
}

pub(super) fn entry(source: &Source, language: Language) -> Entry {
    let get = |field| source.get(field);
    let mut entry = Entry::default();
    let year = match get(SourceField::Year) {
        "" => language.pick("(б. г.)", "(n.d.)").to_owned(),
        year => format!("({year})"),
    };
    let names = names(&source.authors);
    // Название отдельного издания пишут курсивом, статьи — прямо.
    let container = match source.kind.has_container() {
        true => get(SourceField::Container),
        false => "",
    };
    let is_whole = container.is_empty();
    let title = get(SourceField::Title);
    if names.is_empty() {
        entry.add("", title, is_whole);
        entry.add(". ", &year, false);
    } else {
        entry.add("", &names, false);
        entry.add(" ", &year, false);
        entry.add(". ", title, is_whole);
    }
    let pages = dashed(get(SourceField::Pages));
    let (volume, issue) = (get(SourceField::Volume), get(SourceField::Issue));
    if source.kind == SourceKind::Section {
        entry.add(". In ", container, true);
        if !pages.is_empty() {
            entry.add(" ", &format!("(pp. {pages})"), false);
        }
    } else {
        entry.add(". ", container, true);
        entry.add(if is_whole { ". " } else { ", " }, volume, true);
        if !issue.is_empty() {
            let separator = if volume.is_empty() { ", " } else { "" };
            entry.add(separator, &format!("({issue})"), false);
        }
        if !is_whole {
            entry.add(", ", &pages, false);
        }
    }
    let publisher = match (get(SourceField::City), get(SourceField::Publisher)) {
        ("", publisher) => publisher.to_owned(),
        (city, "") => city.to_owned(),
        (city, publisher) => format!("{city}: {publisher}"),
    };
    entry.add(". ", &publisher, false);
    let url = get(SourceField::Url);
    if !url.is_empty() {
        let sign = language.pick("Получено из", "Retrieved from");
        entry.add(". ", &format!("{sign} {url}"), false);
        // Точка в конце адреса стала бы его частью.
        return entry;
    }
    entry.close()
}
