//! Лист из файла и из книги редактора.

use std::collections::HashMap;

use ro_calc::{Cell, CellKey, FormulaKind, Value};
use ro_codecs::xml::XmlTree;
use ro_drawing::Theme;
use ro_opc::ns;
use ro_sheets::{SheetLayout, Workbook};
use ro_xlsx::units::width_points;

use super::styles::{is_on, number, runs};
use crate::{Columns, Row, Run, Sheet};

pub(super) fn sheet(
    tree: &XmlTree,
    workbook: &Workbook,
    layout: &SheetLayout,
    strings: &HashMap<usize, Vec<Run>>,
    theme: &Theme,
) -> Sheet {
    let data = workbook.book.sheet(layout.id);
    let mut sheet = Sheet {
        name: data.map_or_else(String::new, |data| data.name.to_string()),
        code_name: layout.code_name.clone(),
        visibility: layout.visibility,
        merged: layout.merged.clone(),
        frozen: layout.frozen,
        hides_grid: !layout.show_grid,
        default_width: Some(layout.default_width),
        ..Sheet::default()
    };
    if let Some(data) = data {
        for (cell, value) in data.values() {
            if !value.is_blank() {
                sheet.cells.entry(cell).or_default().value = value.clone();
            }
        }
        for (cell, formula) in data.formulas() {
            let entry = sheet.cells.entry(cell).or_default();
            entry.formula = Some(match formula.kind {
                // Разлив чужие форматы не знают: остаётся формула массива.
                FormulaKind::Dynamic => {
                    let key = CellKey::new(layout.id, cell);
                    let range = workbook.book.spill_range(key);
                    let (rows, columns) =
                        range.map_or((1, 1), |range| (range.rows(), range.columns()));
                    let mut formula = (**formula).clone();
                    formula.kind = FormulaKind::Array { rows, columns };
                    formula.into()
                }
                _ => formula.clone(),
            });
        }
    }
    for (cell, style) in &layout.styles {
        sheet.cells.entry(*cell).or_default().look = style.0 as usize;
    }
    rest(tree, &mut sheet, ro_xlsx::digit(workbook));
    rich(tree, strings, theme, &mut sheet);
    sheet
}

/// Размеры, группы и вид, которых нет в модели редактора.
fn rest(tree: &XmlTree, sheet: &mut Sheet, digit: f64) {
    let root = tree.root();
    let child = |name: &str| tree.child(root, ns::SHEET, name);
    let tab = child("sheetPr").and_then(|node| tree.child(node, ns::SHEET, "tabColor"));
    let tab = tab.and_then(|node| ro_drawing::parse_hex(&tree.attribute(node, "rgb")?));
    sheet.tab = tab;
    if let Some(node) = child("sheetFormatPr")
        && is_on(tree, node, "customHeight")
    {
        sheet.default_height = number(tree, node, "defaultRowHeight");
    }
    let view = child("sheetViews").and_then(|node| tree.elements(node).next());
    if let Some(view) = view {
        sheet.is_from_right = is_on(tree, view, "rightToLeft");
        sheet.zoom = number(tree, view, "zoomScale");
    }
    let columns = child("cols").into_iter();
    for node in columns.flat_map(|list| tree.children_named(list, ns::SHEET, "col")) {
        let get = |name: &str| number::<u32>(tree, node, name);
        let Some((first, last)) = get("min").zip(get("max")).filter(|(first, _)| *first > 0) else {
            continue;
        };
        sheet.columns.push(Columns {
            first: first - 1,
            last: last.clamp(first, ro_calc::MAX_COLUMNS) - 1,
            width: number(tree, node, "width").map(|width| width_points(width, digit)),
            look: number(tree, node, "style").unwrap_or(0),
            is_hidden: is_on(tree, node, "hidden"),
            level: number(tree, node, "outlineLevel").unwrap_or(0),
            is_collapsed: is_on(tree, node, "collapsed"),
        });
    }
    let mut next = 0;
    let rows = child("sheetData").into_iter();
    for node in rows.flat_map(|data| tree.children_named(data, ns::SHEET, "row")) {
        let place = number::<u32>(tree, node, "r").map_or(next, |row| row.saturating_sub(1));
        next = place + 1;
        let is_formatted = is_on(tree, node, "customFormat");
        let row = Row {
            height: number(tree, node, "ht").filter(|_| is_on(tree, node, "customHeight")),
            look: number(tree, node, "s").filter(|_| is_formatted),
            is_hidden: is_on(tree, node, "hidden"),
            level: number(tree, node, "outlineLevel").unwrap_or(0),
            is_collapsed: is_on(tree, node, "collapsed"),
        };
        if row != Row::default() {
            sheet.rows.insert(place, row);
        }
    }
}

/// Возвращает ячейкам оформление частей текста.
fn rich(tree: &XmlTree, strings: &HashMap<usize, Vec<Run>>, theme: &Theme, sheet: &mut Sheet) {
    let Some(data) = tree.child(tree.root(), ns::SHEET, "sheetData") else {
        return;
    };
    for row in tree.elements(data) {
        for node in tree.elements(row) {
            let own = match tree.attribute(node, "t").as_deref() {
                Some("s") if !strings.is_empty() => {
                    let index = tree.child(node, ns::SHEET, "v");
                    let index = index.and_then(|node| tree.text(node).trim().parse().ok());
                    index.and_then(|index: usize| strings.get(&index).cloned())
                }
                Some("inlineStr") => {
                    let item = tree.child(node, ns::SHEET, "is");
                    item.map(|item| runs(tree, item, theme))
                }
                _ => None,
            };
            let cell = tree
                .attribute(node, "r")
                .and_then(|name| Cell::parse(&name));
            let (Some(own), Some(cell)) = (own, cell) else {
                continue;
            };
            if let Some(entry) = sheet.cells.get_mut(&cell)
                && let Value::Text(text) = &entry.value
                && own.iter().map(|run| run.text.as_str()).collect::<String>() == **text
            {
                entry.runs = own;
            }
        }
    }
}
