//! Подписи страниц вроде «iv» или «А-3». В файле они заданы диапазонами,
//! поэтому после перестановки диапазоны собираются заново.

use hayro_interpret::hayro_syntax::object::{Array, Dict, Object};
use ro_pdf::{Document, PageSource};

use crate::syntax::Entries;

/// Предел вложенности дерева и числа диапазонов.
const MAX_LEVELS: usize = 32;
const MAX_RANGES: usize = 40_000;

#[derive(Debug, Clone, PartialEq)]
struct Label {
    style: Option<Vec<u8>>,
    prefix: Option<Vec<u8>>,
    number: u32,
}

/// Новое дерево подписей. `None` — в файле их нет.
pub(super) fn write(root: &Dict<'_>, count: usize, document: &Document) -> Option<Vec<u8>> {
    let tree = root.get::<Dict<'_>>("PageLabels")?;
    let mut ranges = Vec::new();
    collect(&tree, 0, &mut ranges);
    ranges.sort_by_key(|(start, _)| *start);
    let known: Vec<Option<Label>> = (0..count).map(|page| label(&ranges, page)).collect();
    let mut output = b"<</Nums[".to_vec();
    let mut last: Option<Label> = None;
    for (index, page) in document.pages.iter().enumerate() {
        let own = match page.source {
            PageSource::File(page) => known.get(page).cloned().flatten(),
            _ => None,
        };
        // У вставленной страницы подпись — её порядковый номер.
        let own = own.unwrap_or_else(|| Label {
            style: Some(b"/D".to_vec()),
            prefix: None,
            number: index as u32 + 1,
        });
        let continues = last.is_some_and(|last| {
            let next = last.number.saturating_add(1);
            Label {
                number: next,
                ..last
            } == own
        });
        if !continues {
            let mut entries = Entries::default();
            for (key, value) in [("S", &own.style), ("P", &own.prefix)] {
                if let Some(value) = value {
                    entries.set(key, value.as_slice());
                }
            }
            entries.set("St", own.number.to_string());
            output.extend_from_slice(format!("{index} ").as_bytes());
            output.extend_from_slice(&entries.to_bytes());
            output.push(b'\n');
        }
        last = Some(own);
    }
    output.extend_from_slice(b"]>>");
    Some(output)
}

fn collect(node: &Dict<'_>, level: usize, output: &mut Vec<(usize, Label)>) {
    if level > MAX_LEVELS || output.len() > MAX_RANGES {
        return;
    }
    if let Some(list) = node.get::<Array<'_>>("Nums") {
        let values: Vec<Object<'_>> = list.iter::<Object<'_>>().collect();
        for pair in values.as_chunks::<2>().0 {
            let [start, dict] = pair.clone();
            let start = start
                .into_i32()
                .and_then(|start| usize::try_from(start).ok());
            if let (Some(start), Some(dict)) = (start, dict.into_dict()) {
                output.push((start, read(&dict)));
            }
        }
    }
    if let Some(kids) = node.get::<Array<'_>>("Kids") {
        for kid in kids.iter::<Dict<'_>>() {
            collect(&kid, level + 1, output);
        }
    }
}

fn read(dict: &Dict<'_>) -> Label {
    let entries = Entries::parse(dict.data()).unwrap_or_default();
    let raw = |key: &str| entries.get(key).map(<[u8]>::to_vec);
    Label {
        style: raw("S"),
        prefix: raw("P"),
        number: dict
            .get::<i32>("St")
            .and_then(|start| u32::try_from(start).ok())
            .unwrap_or(1),
    }
}

fn label(ranges: &[(usize, Label)], page: usize) -> Option<Label> {
    let after = ranges.partition_point(|(start, _)| *start <= page);
    let (start, first) = ranges.get(after.checked_sub(1)?)?;
    let shift = u32::try_from(page - start).unwrap_or(u32::MAX);
    Some(Label {
        number: first.number.saturating_add(shift),
        ..first.clone()
    })
}
