//! Закреплённая область листа.

use ro_calc::Cell;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;
use ro_sheets::SheetLayout;

use super::after;

/// `known` — закрепление в исходном файле. Без изменений вид листа остаётся
/// как был.
pub(super) fn write(tree: &XmlTree, known: Cell, layout: &SheetLayout, patch: &mut Patch) {
    if known == layout.frozen {
        return;
    }
    let root = tree.root();
    let p = tree.prefix(root);
    let list = tree.child(root, ns::SHEET, "sheetViews");
    let view = list.and_then(|list| tree.child(list, ns::SHEET, "sheetView"));
    let Some(view) = view else {
        let panes = panes(p, layout.frozen, "");
        let xml = format!(
            "<{p}sheetViews><{p}sheetView workbookViewId=\"0\">{panes}</{p}sheetView></{p}sheetViews>"
        );
        match list {
            Some(list) => patch.replace(tree.span(list), xml),
            None => patch.insert(after(tree, &["sheetPr", "dimension"]), xml),
        }
        return;
    };
    let panes = panes(p, layout.frozen, &active_cell(tree, view));
    // Закрепление считается от первой строки, прокрутка сместила бы его.
    patch.set_attribute(tree, view, "topLeftCell", None);
    let Some(inner) = tree.inner(view) else {
        let end = tree.span(view).end;
        let name = tree.qualified_name(view);
        patch.replace(end - 2..end, format!(">{panes}</{name}>"));
        return;
    };
    patch.insert(inner.start, panes);
    for name in ["pane", "selection"] {
        for node in tree.children_named(view, ns::SHEET, name) {
            patch.delete(tree.span(node));
        }
    }
}

/// Атрибуты выделения той области, в которой стоял курсор.
fn active_cell(tree: &XmlTree, view: NodeId) -> String {
    let pane = tree.child(view, ns::SHEET, "pane");
    let active = pane.and_then(|pane| tree.attribute(pane, "activePane"));
    let active = active.as_deref().unwrap_or("topLeft");
    let mut selections = tree.children_named(view, ns::SHEET, "selection");
    let found = selections.find(|node| {
        let own = tree.attribute(*node, "pane");
        own.as_deref().unwrap_or("topLeft") == active
    });
    let attributes = found.map(|node| tree.attributes(node)).unwrap_or_default();
    attributes
        .iter()
        .filter(|known| matches!(known.local, "activeCell" | "activeCellId" | "sqref"))
        .map(|known| format!(" {}=\"{}\"", known.local, escape_attribute(&known.value)))
        .collect()
}

/// Описание областей и выделений в них. `active` — готовые атрибуты.
fn panes(p: &str, frozen: Cell, active: &str) -> String {
    let (rows, columns) = (frozen.row, frozen.column);
    let names: &[&str] = match (rows > 0, columns > 0) {
        (false, false) if active.is_empty() => return String::new(),
        (false, false) => return format!("<{p}selection{active}/>"),
        (true, false) => &["bottomLeft"],
        (false, true) => &["topRight"],
        (true, true) => &["topRight", "bottomLeft", "bottomRight"],
    };
    let split = |name: &str, count: u32| match count {
        0 => String::new(),
        _ => format!(" {name}=\"{count}\""),
    };
    let (x, y) = (split("xSplit", columns), split("ySplit", rows));
    let main = names[names.len() - 1];
    let mut xml =
        format!("<{p}pane{x}{y} topLeftCell=\"{frozen}\" activePane=\"{main}\" state=\"frozen\"/>");
    for name in names {
        let active = if *name == main { active } else { "" };
        xml.push_str(&format!("<{p}selection pane=\"{name}\"{active}/>"));
    }
    xml
}
