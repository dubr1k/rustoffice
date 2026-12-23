//! Закреплённая область и описание столбцов.

use ro_calc::{Cell, MAX_COLUMNS};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;

use super::context::set;
use super::track::Track;
use crate::read::number;

pub(super) fn views(tree: &XmlTree, list: NodeId, track: &Track, patch: &mut Patch) {
    for view in tree.children_named(list, ns::SHEET, "sheetView") {
        let Some(pane) = tree.child(view, ns::SHEET, "pane") else {
            continue;
        };
        let state = tree.attribute(pane, "state");
        if !matches!(state.as_deref(), Some("frozen" | "frozenSplit")) {
            continue;
        }
        let count = |name, rows| {
            let known = number::<f64>(tree, pane, name).unwrap_or(0.0).max(0.0) as u32;
            (known, track.split(known, rows))
        };
        let (old_x, x) = count("xSplit", false);
        let (old_y, y) = count("ySplit", true);
        let lost = (old_x > 0 && x == 0) || (old_y > 0 && y == 0);
        if lost {
            forget_panes(tree, view, x > 0, y > 0, patch);
        }
        if x == 0 && y == 0 {
            patch.delete(tree.span(pane));
            continue;
        }
        for (name, known, count) in [("xSplit", old_x, x), ("ySplit", old_y, y)] {
            if known != count {
                let value = (count > 0).then(|| count.to_string());
                patch.set_attribute(tree, pane, name, value.as_deref());
            }
        }
        if lost {
            let active = if x > 0 { "topRight" } else { "bottomLeft" };
            set(tree, pane, "activePane", active, patch);
        }
        // Прокрученная часть начинается сразу за закреплённой.
        let corner = Cell::new(y, x).to_string();
        set(tree, pane, "topLeftCell", &corner, patch);
    }
}

/// Убирает выделения областей, которых больше нет.
fn forget_panes(tree: &XmlTree, view: NodeId, columns: bool, rows: bool, patch: &mut Patch) {
    for node in tree.children_named(view, ns::SHEET, "selection") {
        let is_known = match tree.attribute(node, "pane").as_deref() {
            Some("topRight") => columns,
            Some("bottomLeft") => rows,
            Some("bottomRight") => columns && rows,
            _ => true,
        };
        if !is_known {
            patch.delete(tree.span(node));
        }
    }
}

/// Описание столбцов. Вставленные внутрь общей записи столбцы в неё не входят.
pub(super) fn columns(tree: &XmlTree, list: NodeId, track: &Track, patch: &mut Patch) {
    if !track.moves_columns() {
        return;
    }
    let mut items = String::new();
    for node in tree.children_named(list, ns::SHEET, "col") {
        let bounds = number::<u32>(tree, node, "min").zip(number::<u32>(tree, node, "max"));
        let Some((first, last)) = bounds.filter(|(first, _)| *first > 0) else {
            continue;
        };
        let last = last.min(MAX_COLUMNS);
        let mut runs: Vec<(u32, u32)> = Vec::new();
        for moved in (first - 1..last).filter_map(|column| track.column(column)) {
            match runs.last_mut() {
                Some((_, end)) if *end + 1 == moved => *end = moved,
                _ => runs.push((moved, moved)),
            }
        }
        // Запись до края листа остаётся записью до края.
        if last == MAX_COLUMNS
            && let Some((_, end)) = runs.last_mut()
        {
            *end = MAX_COLUMNS - 1;
        }
        let name = tree.qualified_name(node);
        let attributes: String = tree
            .attributes(node)
            .into_iter()
            .filter(|attribute| !matches!(attribute.local, "min" | "max"))
            .map(|known| format!(" {}=\"{}\"", known.local, escape_attribute(&known.value)))
            .collect();
        for (first, last) in runs {
            let (first, last) = (first + 1, last + 1);
            items.push_str(&format!(
                "<{name} min=\"{first}\" max=\"{last}\"{attributes}/>"
            ));
        }
    }
    if items.is_empty() {
        patch.delete(tree.span(list));
    } else if let Some(inner) = tree.inner(list) {
        patch.replace(inner, items);
    }
}
