//! Краткая запись по ГОСТ Р 7.0.5: «Иванов И. И. Склад. — М. : Наука, 2020.»

use ro_i18n::Language;

use super::entry::dashed;
use super::{Authors, Entry, Source, SourceField, SourceKind};

/// Автор в ссылке: до двух фамилий, иначе первая и «и др.»
pub(super) fn name(authors: &Authors, language: Language) -> String {
    let last = |at: usize| authors.people[at].last.trim();
    match authors.people.len() {
        0 => authors.group.trim().to_owned(),
        1 => last(0).to_owned(),
        2 => format!("{}, {}", last(0), last(1)),
        _ => format!("{} {}", last(0), language.pick("и др.", "et al.")),
    }
}

/// Авторы в списке: до трёх, иначе первый и «и др.»
fn names(authors: &Authors, language: Language) -> String {
    let people = authors.people.iter();
    let one = |person: &super::Person| {
        let name = format!("{} {}", person.last.trim(), person.initials());
        name.trim().to_owned()
    };
    match authors.people.len() {
        0 => authors.group.trim().to_owned(),
        1..=3 => people.map(one).collect::<Vec<_>>().join(", "),
        _ => {
            let first = people.take(1).map(one).collect::<String>();
            format!("{first} {}", language.pick("и др.", "et al."))
        }
    }
}

pub(super) fn entry(source: &Source, language: Language) -> Entry {
    let get = |field| source.get(field);
    let mut entry = Entry::default();
    let names = names(&source.authors, language);
    let separator = if names.ends_with('.') { " " } else { ". " };
    entry.add("", &names, false);
    entry.add(separator, get(SourceField::Title), false);
    if source.kind.has_container() {
        entry.add(" // ", get(SourceField::Container), false);
    }
    if source.kind.is_online() {
        let mark = language.pick("[Электронный ресурс]", "[Electronic resource]");
        entry.add(" ", mark, false);
    }
    let publisher = match (get(SourceField::City), get(SourceField::Publisher)) {
        ("", publisher) => publisher.to_owned(),
        (city, "") => city.to_owned(),
        (city, publisher) => format!("{city} : {publisher}"),
    };
    let has_publisher = !publisher.is_empty();
    entry.add(". — ", &publisher, false);
    let year = if has_publisher { ", " } else { ". — " };
    entry.add(year, get(SourceField::Year), false);
    let part = |field, sign: &str| match get(field) {
        "" => String::new(),
        value => format!("{sign} {value}"),
    };
    let volume = part(SourceField::Volume, language.pick("Т.", "Vol."));
    let issue = part(SourceField::Issue, language.pick("№", "No."));
    let has_volume = !volume.is_empty();
    entry.add(". — ", &volume, false);
    entry.add(if has_volume { ", " } else { ". — " }, &issue, false);
    let pages = dashed(get(SourceField::Pages));
    if !pages.is_empty() {
        // У книги целиком указан её объём, у статьи — место.
        let is_whole = matches!(source.kind, SourceKind::Book | SourceKind::Report);
        let is_count = is_whole && pages.chars().all(|symbol| symbol.is_ascii_digit());
        let pages = match is_count {
            true => format!("{pages} {}", language.pick("с.", "p.")),
            false => format!("{} {pages}", language.pick("С.", "P.")),
        };
        entry.add(". — ", &pages, false);
    }
    let url = get(SourceField::Url);
    if !url.is_empty() {
        entry.add(". — ", &format!("URL: {url}"), false);
        let accessed = get(SourceField::Accessed);
        if !accessed.is_empty() {
            let sign = language.pick("дата обращения", "accessed");
            entry.add(" ", &format!("({sign}: {})", date(accessed)), false);
        }
    }
    entry.close()
}

/// `2026-12-22` записывается как `22.12.2026`.
fn date(text: &str) -> String {
    let parts: Vec<&str> = text.split('-').collect();
    match parts.as_slice() {
        [year, month, day] => format!("{day}.{month}.{year}"),
        _ => text.to_owned(),
    }
}
