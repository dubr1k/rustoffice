//! Структура файла LaTeX: разделы, метки, источники и подключённые файлы.

use std::ops::Range;

use ro_latex::{Contents, FileKind, contents};
use ro_source::Source;
use serde_json::Map;

use crate::{Item, Overview};

/// Команда раздела в исходнике.
pub(super) fn section(source: &Source, index: usize) -> Option<Range<usize>> {
    let found = contents(source.text());
    found.sections.get(index).map(|one| one.range.clone())
}

pub(super) fn title(source: &Source, index: usize) -> String {
    let found = contents(source.text());
    let section = found.sections.into_iter().nth(index);
    section.map(|one| one.title).unwrap_or_default()
}

pub(super) fn overview(source: &Source) -> Overview {
    let found = contents(source.text());
    let mut counts = Map::new();
    counts.insert("lines".into(), source.text().split('\n').count().into());
    counts.insert("headings".into(), found.sections.len().into());
    counts.insert("labels".into(), found.labels.len().into());
    counts.insert("citations".into(), found.citations.len().into());
    counts.insert("sources".into(), found.entries.len().into());
    counts.insert("files".into(), found.files.len().into());
    Overview {
        counts,
        outline: outline(source, &found),
    }
}

fn outline(source: &Source, found: &Contents) -> Vec<Item> {
    let top = found.sections.iter().map(|one| one.level).min();
    let sections = found.sections.iter().enumerate().map(|(index, one)| {
        let level = one.level - top.unwrap_or(0) + 1;
        let item = Item::new(format!("h{}", index + 1), "heading", &one.title);
        (one.range.start, item.with("level", level))
    });
    // Адрес имени — его строка, она станет известна ниже.
    let named = |kind, name: &str, range: &Range<usize>| (range.start, Item::new("", kind, name));
    let files = found.files.iter().filter(|one| one.kind != FileKind::Style);
    let files = files.map(|one| named("file", &one.address, &one.range));
    let labels = found.labels.iter();
    let labels = labels.map(|one| named("label", &one.name, &one.range));
    let entries = found.entries.iter();
    let entries = entries.map(|one| named("source", &one.name, &one.range));
    let mut items: Vec<(usize, Item)> =
        sections.chain(files).chain(labels).chain(entries).collect();
    items.sort_by_key(|(at, _)| *at);
    let bytes = source.text().as_bytes();
    let (mut line, mut from) = (1, 0);
    let lines = items.into_iter().map(|(at, item)| {
        line += bytes[from..at]
            .iter()
            .filter(|byte| **byte == b'\n')
            .count();
        from = at;
        match item.at.is_empty() {
            true => Item {
                at: line.to_string(),
                ..item
            },
            false => item.with("line", line),
        }
    });
    lines.collect()
}
