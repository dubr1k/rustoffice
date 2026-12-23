//! Повтор строк заголовка: признак `w:tblHeader` в свойствах строк.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::Table;

use super::edits::Edits;
use crate::read::body::collect;
use crate::read::toggle;

/// Признак повтора. Без своего префикса у документа он объявлен на месте.
pub(super) fn mark(prefix: &str) -> String {
    match prefix {
        "" => format!("<w:tblHeader xmlns:w=\"{}\"/>", ns::WORD),
        p => format!("<{p}tblHeader/>"),
    }
}

/// Свойства новой строки, у образца которой их нет.
pub(super) fn properties(prefix: &str) -> String {
    format!("<{prefix}trPr>{}</{prefix}trPr>", mark(prefix))
}

/// Место признака среди свойств: перед исправлениями строки.
pub(super) fn place(tree: &XmlTree, properties: NodeId) -> Option<usize> {
    let mut parts = tree.elements(properties);
    let last = parts.find(|node| {
        let names = ["ins", "del", "trPrChange"];
        names.iter().any(|name| tree.is(*node, ns::WORD, name))
    });
    match last {
        Some(node) => Some(tree.span(node).start),
        None => tree.inner(properties).map(|inner| inner.end),
    }
}

/// Меняет признак у строк, которые остались из файла.
pub(super) fn write(tree: &XmlTree, node: NodeId, prefix: &str, table: &Table, edits: &mut Edits) {
    let mut rows = Vec::new();
    collect(tree, node, "tr", &mut rows);
    for line in &table.row_lines {
        let row = line.origin.and_then(|origin| rows.get(origin as usize));
        let Some(row) = row else { continue };
        let known = tree.child(*row, ns::WORD, "trPr");
        let was = known.and_then(|node| toggle(tree, node, "tblHeader")) == Some(true);
        if was == line.is_heading {
            continue;
        }
        let Some(known) = known else {
            // Перед свойствами строки стоят только исключения из границ.
            let before = tree.child(*row, ns::WORD, "tblPrEx");
            let at = match before {
                Some(node) => tree.span(node).end,
                None => tree.open_tag(*row).end,
            };
            edits.insert(at, properties(prefix));
            continue;
        };
        for old in tree.children_named(known, ns::WORD, "tblHeader") {
            edits.delete(tree.span(old));
        }
        if !line.is_heading {
            continue;
        }
        match place(tree, known) {
            Some(at) => edits.insert(at, mark(prefix)),
            None => edits.replace(tree.span(known), properties(prefix)),
        }
    }
}
