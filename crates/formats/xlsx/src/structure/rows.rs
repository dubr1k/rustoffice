//! Номера строк и адреса ячеек.

use ro_calc::{Cell, Range};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::context::set;
use super::track::Track;
use crate::read::cells::rows;
use crate::read::position;

pub(super) fn write(tree: &XmlTree, data: NodeId, track: &Track, patch: &mut Patch) {
    for (row, node) in rows(tree, data) {
        let Some(moved) = track.row(row) else {
            patch.delete(tree.span(node));
            continue;
        };
        set(tree, node, "r", &(moved + 1).to_string(), patch);
        if track.moves_columns() {
            // Подсказка о занятых столбцах необязательна.
            patch.set_attribute(tree, node, "spans", None);
        }
        let mut next = 0;
        for child in tree.elements(node) {
            let cell = position(tree.attribute(child, "r").as_deref(), row, next);
            next = cell.column + 1;
            let Some(column) = track.column(cell.column) else {
                patch.delete(tree.span(child));
                continue;
            };
            let cell = Cell::new(moved, column);
            set(tree, child, "r", &cell.to_string(), patch);
            let Some(formula) = tree.child(child, ns::SHEET, "f") else {
                continue;
            };
            if let Some(text) = tree.attribute(formula, "ref")
                && let Some(range) = Range::parse(&text)
            {
                let range = track.range(range).unwrap_or(Range::cell(cell));
                set(tree, formula, "ref", &range.to_string(), patch);
            }
        }
    }
}
