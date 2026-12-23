use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::number;
use crate::text::decode;

/// Общие строки книги. Оформление внутри строки остаётся в файле.
#[derive(Debug, Default)]
pub(crate) struct Strings {
    items: Vec<Arc<str>>,
    /// Строки без внутреннего оформления: их можно использовать повторно.
    plain: HashMap<Arc<str>, usize>,
    /// Номера строк, части которых оформлены по-разному.
    rich: HashSet<usize>,
    /// Чтения японского текста по номеру строки.
    readings: HashMap<usize, Arc<str>>,
}

impl Strings {
    pub fn read(tree: &XmlTree) -> Self {
        let mut output = Self::default();
        for (index, node) in tree
            .children_named(tree.root(), ns::SHEET, "si")
            .enumerate()
        {
            let text: Arc<str> = string_text(tree, node).into();
            let reading = reading(tree, node, &text);
            if let Some(reading) = reading {
                output.readings.insert(index, reading);
            } else if tree.child(node, ns::SHEET, "r").is_none() {
                output.plain.entry(Arc::clone(&text)).or_insert(index);
            }
            if is_rich(tree, node) {
                output.rich.insert(index);
            }
            output.items.push(text);
        }
        output
    }

    pub fn get(&self, index: usize) -> Option<Arc<str>> {
        self.items.get(index).cloned()
    }

    pub fn is_rich(&self, index: usize) -> bool {
        self.rich.contains(&index)
    }

    pub fn reading(&self, index: usize) -> Option<&Arc<str>> {
        self.readings.get(&index)
    }

    /// Строка с таким же текстом и чтением.
    pub fn find(&self, text: &str, reading: Option<&str>) -> Option<usize> {
        let Some(reading) = reading else {
            return self.plain.get(text).copied();
        };
        let mut known = self.readings.iter();
        let found = known.find(|(index, known)| {
            known.as_ref() == reading && self.items.get(**index).is_some_and(|own| **own == *text)
        });
        found.map(|(index, _)| *index)
    }
}

/// Есть ли внутри строки собственное оформление.
pub(crate) fn is_rich(tree: &XmlTree, node: NodeId) -> bool {
    let mut runs = tree.children_named(node, ns::SHEET, "r");
    runs.any(|run| tree.child(run, ns::SHEET, "rPr").is_some())
}

/// Чтение строки: участки с подписью `rPh` заменяются ею, остальной текст
/// остаётся. Границы участков считаются в единицах UTF-16.
pub(crate) fn reading(tree: &XmlTree, node: NodeId, text: &str) -> Option<Arc<str>> {
    let mut parts: Vec<(usize, usize, String)> = tree
        .children_named(node, ns::SHEET, "rPh")
        .filter_map(|part| {
            let shown = tree.child(part, ns::SHEET, "t")?;
            let (start, end) = (number(tree, part, "sb")?, number(tree, part, "eb")?);
            Some((start, end, decode(&tree.text(shown)).into_owned()))
        })
        .collect();
    if parts.is_empty() {
        return None;
    }
    parts.sort_by_key(|part| part.0);
    let units: Vec<u16> = text.encode_utf16().collect();
    let (mut output, mut at) = (String::new(), 0);
    for (start, end, shown) in parts {
        let between = units.get(at..start);
        if start > end || end > units.len() {
            continue;
        }
        let Some(between) = between else { continue };
        output.push_str(&String::from_utf16_lossy(between));
        output.push_str(&shown);
        at = end;
    }
    output.push_str(&String::from_utf16_lossy(&units[at..]));
    Some(output.into())
}

/// Текст строки: единственный `t` или участки `r`. Фонетическая подпись `rPh`
/// в текст не входит.
pub(crate) fn string_text(tree: &XmlTree, node: NodeId) -> String {
    let mut output = String::new();
    for child in tree.elements(node) {
        if tree.is(child, ns::SHEET, "t") {
            output.push_str(&decode(&tree.text(child)));
        } else if tree.is(child, ns::SHEET, "r")
            && let Some(text) = tree.child(child, ns::SHEET, "t")
        {
            output.push_str(&decode(&tree.text(text)));
        }
    }
    output
}
