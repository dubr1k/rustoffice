//! Разделы Writer для агентов: виды разрыва и сводка разметки.
use ro_writer::{Column, Document, SectionStart};
use serde_json::json;

use crate::Item;

const STARTS: [(&str, SectionStart); 4] = [
    ("next_page", SectionStart::NextPage),
    ("continuous", SectionStart::Continuous),
    ("even_page", SectionStart::EvenPage),
    ("odd_page", SectionStart::OddPage),
];

/// Разбирает вид разрыва. `true` и `false` остались от первых версий.
pub(super) fn start(value: &str) -> Option<Option<SectionStart>> {
    match value {
        "true" => Some(Some(SectionStart::NextPage)),
        "false" | "none" => Some(None),
        _ => {
            let known = STARTS.iter().find(|(name, _)| *name == value)?;
            Some(Some(known.1))
        }
    }
}

pub(super) fn name(start: SectionStart) -> &'static str {
    let known = STARTS.iter().find(|(_, known)| *known == start);
    known.map_or("next_column", |(name, _)| *name)
}

/// Колонки в виде `ширина:промежуток` через пробел, длины в пунктах.
pub(super) fn columns(value: &str, points: impl Fn(&str) -> Option<u32>) -> Option<Vec<Column>> {
    let mut output = Vec::new();
    for item in value.split_whitespace() {
        if output.len() == usize::from(ro_writer::Columns::MAX) {
            return None;
        }
        let (width, gap) = item.split_once(':').unwrap_or((item, "0"));
        output.push(Column {
            width: points(width)?,
            gap: points(gap)?,
        });
    }
    (!output.is_empty()).then_some(output)
}

/// Разделы документа. Адрес — первый абзац раздела: через него меняют
/// разметку. Единственный раздел в сводку не попадает.
pub(super) fn describe(document: &Document) -> Vec<Item> {
    let mut output = Vec::new();
    let mut paragraphs = document.paragraphs().iter();
    for (end, section) in document.sections() {
        let Some(first) = paragraphs.next() else {
            break;
        };
        if end != Some(first.id) {
            for paragraph in paragraphs.by_ref() {
                if Some(paragraph.id) == end {
                    break;
                }
            }
        }
        let points = |value: u32| f64::from(value) / 20.0;
        let page = section.page;
        let mut item = Item::new(first.id.to_string(), "section", String::new())
            .with("width", points(page.width))
            .with("height", points(page.height))
            .with("margin_left", points(page.margin_left))
            .with("margin_right", points(page.margin_right))
            .with("margin_top", points(page.margin_top))
            .with("margin_bottom", points(page.margin_bottom))
            .with("columns", section.columns.count);
        if !output.is_empty() {
            item = item.with("start", name(section.start));
        }
        if !section.columns.own.is_empty() {
            let own = section.columns.own.iter();
            let own = own.map(|column| json!([points(column.width), points(column.gap)]));
            item = item.with("column_widths", own.collect::<Vec<_>>());
        }
        if let Some(number) = section.number {
            item = item.with("number", number);
        }
        output.push(item);
    }
    if output.len() < 2 {
        output.clear();
    }
    output
}
