//! Размеры, закрепление и скрытие строк и столбцов.

use ro_calc::{Cell, MAX_COLUMNS, Range, SheetId};
use ro_codecs::xml::XmlTree;
use ro_opc::ns;
use ro_sheets::{SheetLayout, StyleId, Workbook};

use super::cells::rows;
use super::{flag, number};
use crate::units::{width_base, width_points};

/// До какого столбца читается ширина записи, которая тянется до края листа.
/// Дальше показывается обычная ширина, а в файле остаётся своя.
const TAIL_WIDTHS: u32 = 1024;

/// `digit` — ширина цифры шрифта книги.
pub(crate) fn read_layout(tree: &XmlTree, layout: &mut SheetLayout, digit: f64) {
    let root = tree.root();
    layout.default_width = width_base(8.0, digit);
    let properties = tree.child(root, ns::SHEET, "sheetPr");
    let name = properties.and_then(|node| tree.attribute(node, "codeName"));
    layout.code_name = name
        .filter(|name| !name.is_empty())
        .map(|name| name.into_owned());
    if let Some(node) = tree.child(root, ns::SHEET, "sheetFormatPr") {
        if let Some(height) = number(tree, node, "defaultRowHeight") {
            layout.default_height = height;
        }
        let width = number::<f64>(tree, node, "defaultColWidth");
        let base = number::<f64>(tree, node, "baseColWidth");
        let width = width.map(|width| width_points(width.clamp(0.0, 255.0), digit));
        let base = base.map(|base| width_base(base.clamp(0.0, 255.0), digit));
        if let Some(width) = width.or(base) {
            layout.default_width = width;
        }
    }
    if let Some(list) = tree.child(root, ns::SHEET, "cols") {
        for node in tree.children_named(list, ns::SHEET, "col") {
            read_column(tree, node, layout, digit);
        }
    }
    if let Some(data) = tree.child(root, ns::SHEET, "sheetData") {
        for (row, node) in rows(tree, data) {
            if let Some(height) = number(tree, node, "ht") {
                layout.heights.insert(row, height);
            }
            if flag(tree, node, "customFormat") == Some(true) {
                let style = number(tree, node, "s").unwrap_or(0);
                layout.row_styles.insert(row, StyleId(style));
            }
        }
    }
    if let Some(list) = tree.child(root, ns::SHEET, "mergeCells") {
        layout.merged = tree
            .children_named(list, ns::SHEET, "mergeCell")
            .filter_map(|node| Range::parse(&tree.attribute(node, "ref")?))
            .collect();
    }
    read_view(tree, layout);
}

fn read_column(tree: &XmlTree, node: ro_codecs::xml::NodeId, layout: &mut SheetLayout, digit: f64) {
    let bounds = number::<u32>(tree, node, "min").zip(number::<u32>(tree, node, "max"));
    let Some((first, last)) = bounds.filter(|(first, _)| *first > 0) else {
        return;
    };
    let width = number(tree, node, "width").map(|width| width_points(width, digit));
    let style = number(tree, node, "style")
        .filter(|style| *style != 0)
        .map(StyleId);
    let hidden = flag(tree, node, "hidden") == Some(true);
    let last = last.min(MAX_COLUMNS);
    // Хвост до края листа обычно задан одной записью, это ширина по умолчанию.
    if last == MAX_COLUMNS && last - first > 1000 && !hidden && style.is_none() {
        if let Some(width) = width {
            let columns = first - 1..last.min(TAIL_WIDTHS);
            layout.widths.extend(columns.map(|column| (column, width)));
        }
        return;
    }
    for column in first - 1..last {
        if let Some(width) = width {
            layout.widths.insert(column, width);
        }
        if let Some(style) = style {
            layout.column_styles.insert(column, style);
        }
        if hidden {
            layout.hidden_columns.insert(column);
        }
    }
}

fn read_view(tree: &XmlTree, layout: &mut SheetLayout) {
    let view = tree
        .child(tree.root(), ns::SHEET, "sheetViews")
        .and_then(|list| tree.child(list, ns::SHEET, "sheetView"));
    let Some(view) = view else { return };
    layout.show_grid = flag(tree, view, "showGridLines").unwrap_or(true);
    let pane = tree.child(view, ns::SHEET, "pane").filter(|pane| {
        matches!(
            tree.attribute(*pane, "state").as_deref(),
            Some("frozen" | "frozenSplit")
        )
    });
    if let Some(pane) = pane {
        let count = |name| {
            number::<f64>(tree, pane, name)
                .unwrap_or(0.0)
                .clamp(0.0, 1000.0) as u32
        };
        layout.frozen = Cell::new(count("ySplit"), count("xSplit"));
    }
}

/// Скрытые строки влияют на SUBTOTAL и AGGREGATE. Строки, скрытые фильтром,
/// отличаются от скрытых вручную.
pub(super) fn read_hidden_rows(tree: &XmlTree, sheet: SheetId, workbook: &mut Workbook) {
    let root = tree.root();
    let filter = tree
        .child(root, ns::SHEET, "autoFilter")
        .filter(|node| tree.child(*node, ns::SHEET, "filterColumn").is_some())
        .and_then(|node| Range::parse(&tree.attribute(node, "ref")?));
    let Some(data) = tree.child(root, ns::SHEET, "sheetData") else {
        return;
    };
    let (mut hidden, mut filtered) = (Vec::new(), Vec::new());
    for (row, node) in rows(tree, data) {
        if flag(tree, node, "hidden") == Some(true) {
            let inside =
                filter.is_some_and(|range| (range.start.row..=range.end.row).contains(&row));
            if inside { &mut filtered } else { &mut hidden }.push(row);
        }
    }
    workbook.book.set_hidden_rows(sheet, hidden, filtered);
}
