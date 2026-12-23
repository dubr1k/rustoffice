//! Ширина и скрытие столбцов.

use std::collections::BTreeSet;

use ro_codecs::Patch;
use ro_codecs::xml::XmlTree;
use ro_opc::ns;
use ro_sheets::SheetLayout;

use super::sheet::columns_place;
use crate::read::number;
use crate::units::width_characters;

/// Запись `col`: столбцы с первого по последний и остальные атрибуты.
#[derive(Clone)]
struct Entry {
    first: u32,
    last: u32,
    attributes: Vec<(String, String)>,
}

impl Entry {
    fn set(&mut self, change: Change) {
        if let Some(width) = change.width {
            self.set_width(width);
        }
        if let Some(hidden) = change.hidden {
            self.attributes.retain(|(name, _)| name != "hidden");
            if hidden {
                self.attributes.push(("hidden".into(), "1".into()));
            }
        }
    }

    fn set_width(&mut self, width: Option<f64>) {
        self.attributes
            .retain(|(name, _)| !matches!(name.as_str(), "width" | "customWidth" | "bestFit"));
        if let Some(width) = width {
            self.attributes.push(("width".into(), width.to_string()));
            self.attributes.push(("customWidth".into(), "1".into()));
        }
    }
}

/// Что меняется у столбца. `None` оставляет запись файла как есть. Ширина в
/// цифрах шрифта книги.
#[derive(Clone, Copy, PartialEq)]
struct Change {
    width: Option<Option<f64>>,
    hidden: Option<bool>,
}

/// Изменённые столбцы. Соседние с одинаковой правкой собраны вместе: скрытый
/// хвост листа остаётся одной записью.
fn changes(known: &SheetLayout, layout: &SheetLayout, digit: f64) -> Vec<(u32, u32, Change)> {
    let widths = known.widths.keys().chain(layout.widths.keys());
    let hidden = known
        .hidden_columns
        .symmetric_difference(&layout.hidden_columns);
    let columns: BTreeSet<u32> = widths.chain(hidden).copied().collect();
    let mut runs: Vec<(u32, u32, Change)> = Vec::new();
    for column in columns {
        let width = layout.widths.get(&column).copied();
        let is_hidden = layout.hidden_columns.contains(&column);
        let change = Change {
            width: (known.widths.get(&column).copied() != width)
                .then_some(width.map(|width| width_characters(width, digit))),
            hidden: (known.hidden_columns.contains(&column) != is_hidden).then_some(is_hidden),
        };
        if change.width.is_none() && change.hidden.is_none() {
            continue;
        }
        match runs.last_mut() {
            Some((_, last, same)) if *last + 1 == column && *same == change => *last = column,
            _ => runs.push((column, column, change)),
        }
    }
    runs
}

pub(super) fn write(
    tree: &XmlTree,
    known: &SheetLayout,
    layout: &SheetLayout,
    digit: f64,
    patch: &mut Patch,
) {
    let changes = changes(known, layout, digit);
    if changes.is_empty() {
        return;
    }
    let list = tree.child(tree.root(), ns::SHEET, "cols");
    let mut entries: Vec<Entry> = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SHEET, "col"))
        .filter_map(|node| {
            Some(Entry {
                first: number(tree, node, "min")?,
                last: number(tree, node, "max")?,
                attributes: tree
                    .attributes(node)
                    .into_iter()
                    .filter(|attribute| !matches!(attribute.local, "min" | "max"))
                    .map(|attribute| (attribute.local.to_owned(), attribute.value.into_owned()))
                    .collect(),
            })
        })
        .collect();
    for (first, last, change) in changes {
        apply(&mut entries, first + 1, last + 1, change);
    }
    let prefix = tree.prefix(tree.root());
    let items: String = entries
        .iter()
        .filter(|entry| !entry.attributes.is_empty())
        .map(|entry| {
            let attributes: String = entry
                .attributes
                .iter()
                .map(|(name, value)| {
                    format!(" {name}=\"{}\"", ro_codecs::xml::escape_attribute(value))
                })
                .collect();
            let (first, last) = (entry.first, entry.last);
            format!("<{prefix}col min=\"{first}\" max=\"{last}\"{attributes}/>")
        })
        .collect();
    let xml = if items.is_empty() {
        String::new()
    } else {
        format!("<{prefix}cols>{items}</{prefix}cols>")
    };
    match list {
        Some(list) => patch.replace(tree.span(list), xml),
        None => patch.insert(columns_place(tree), xml),
    }
}

/// Выделяет столбцы с `first` по `last` из общих записей и меняет их. Для
/// столбцов без записи добавляет новую.
fn apply(entries: &mut Vec<Entry>, first: u32, last: u32, change: Change) {
    let own = |first: u32, last: u32, attributes: Vec<(String, String)>| {
        let mut entry = Entry {
            first,
            last,
            attributes,
        };
        entry.set(change);
        entry
    };
    let mut output = Vec::with_capacity(entries.len() + 2);
    // Первый столбец, до которого очередь ещё не дошла.
    let mut next = first;
    for entry in std::mem::take(entries) {
        if entry.first > next && next <= last {
            let end = last.min(entry.first - 1);
            output.push(own(next, end, Vec::new()));
            next = end + 1;
        }
        let (from, to) = (entry.first.max(first), entry.last.min(last));
        if from > to {
            output.push(entry);
            continue;
        }
        if entry.first < from {
            output.push(Entry {
                last: from - 1,
                ..entry.clone()
            });
        }
        output.push(own(from, to, entry.attributes.clone()));
        if entry.last > to {
            output.push(Entry {
                first: to + 1,
                ..entry
            });
        }
        next = next.max(to + 1);
    }
    if next <= last {
        output.push(own(next, last, Vec::new()));
    }
    *entries = output;
}
