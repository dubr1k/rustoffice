//! Запись параметров печати. Меняются только отличия, прочие свойства листа
//! и настройки принтера остаются.

use std::collections::BTreeSet;

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range, column_name, syntax::quote_sheet};
use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_attribute, escape_text};
use ro_opc::ns;
use ro_sheets::{PrintScale, PrintSetup, Workbook};

use super::{UP_TO_DRAWING, after};
use crate::XlsxFile;
use crate::read::filter::reference;
use crate::read::print::{AREA, MARGINS, TITLES, names};

/// Элементы до названного по схеме листа.
fn before(name: &str) -> &'static [&'static str] {
    let at = UP_TO_DRAWING.iter().position(|known| *known == name);
    &UP_TO_DRAWING[..at.unwrap_or(UP_TO_DRAWING.len())]
}

pub(super) fn write(tree: &XmlTree, old: &PrintSetup, new: &PrintSetup, patch: &mut Patch) {
    fit(tree, old, new, patch);
    let mut options = Vec::new();
    let flag = |is_on: bool| is_on.then(|| "1".to_owned());
    for (name, from, to) in [
        ("headings", old.has_headings, new.has_headings),
        ("gridLines", old.has_grid, new.has_grid),
        ("horizontalCentered", old.is_centered[0], new.is_centered[0]),
        ("verticalCentered", old.is_centered[1], new.is_centered[1]),
    ] {
        if from != to {
            options.push((name, flag(to)));
        }
    }
    if new.has_grid && !old.has_grid {
        // Со снятым признаком Excel не печатает сетку.
        options.push(("gridLinesSet", None));
    }
    element(tree, "printOptions", &options, patch);
    if old.margins != new.margins {
        let margins = MARGINS.iter().zip(new.margins);
        let margins: Vec<_> = margins
            .map(|(name, value)| (*name, Some(value.to_string())))
            .collect();
        element(tree, "pageMargins", &margins, patch);
    }
    element(tree, "pageSetup", &page(old, new), patch);
    bands(tree, old, new, patch);
    for (name, from, to, limit) in [
        ("rowBreaks", &old.row_breaks, &new.row_breaks, MAX_COLUMNS),
        (
            "colBreaks",
            &old.column_breaks,
            &new.column_breaks,
            MAX_ROWS,
        ),
    ] {
        if from != to {
            breaks(tree, name, to, limit, patch);
        }
    }
}

type Attribute = (&'static str, Option<String>);

/// Меняет атрибуты элемента листа или создаёт его на своём месте.
fn element(tree: &XmlTree, name: &'static str, attributes: &[Attribute], patch: &mut Patch) {
    if attributes.is_empty() {
        return;
    }
    let root = tree.root();
    if let Some(node) = tree.child(root, ns::SHEET, name) {
        for (name, value) in attributes {
            patch.set_attribute(tree, node, name, value.as_deref());
        }
        return;
    }
    let p = tree.prefix(root);
    let attributes: String = attributes
        .iter()
        .filter_map(|(name, value)| {
            let value = escape_attribute(value.as_deref()?);
            Some(format!(" {name}=\"{value}\""))
        })
        .collect();
    if !attributes.is_empty() {
        patch.insert(
            after(tree, before(name)),
            format!("<{p}{name}{attributes}/>"),
        );
    }
}

fn page(old: &PrintSetup, new: &PrintSetup) -> Vec<Attribute> {
    let mut output = Vec::new();
    // Без `pageSetup` бумага считается A4, а без номера внутри него — Letter,
    // поэтому номер пишется при любой правке.
    if old.paper != new.paper
        || old.is_landscape != new.is_landscape
        || old.goes_across != new.goes_across
        || old.scale != new.scale
    {
        output.push(("paperSize", Some(new.paper.to_string())));
    }
    if old.scale != new.scale {
        match new.scale {
            PrintScale::Percent(percent) => {
                output.push(("scale", (percent != 100).then(|| percent.to_string())));
            }
            PrintScale::Fit { wide, tall } => {
                let count = |count: u32| (count != 1).then(|| count.to_string());
                output.push(("fitToWidth", count(wide)));
                output.push(("fitToHeight", count(tall)));
            }
        }
    }
    if old.goes_across != new.goes_across {
        let order = new.goes_across.then(|| "overThenDown".to_owned());
        output.push(("pageOrder", order));
    }
    if old.is_landscape != new.is_landscape {
        let side = if new.is_landscape {
            "landscape"
        } else {
            "portrait"
        };
        output.push(("orientation", Some(side.to_owned())));
    }
    output
}

/// Признак подгонки стоит в свойствах листа, отдельно от числа страниц.
fn fit(tree: &XmlTree, old: &PrintSetup, new: &PrintSetup, patch: &mut Patch) {
    let is_fit = |setup: &PrintSetup| matches!(setup.scale, PrintScale::Fit { .. });
    if is_fit(old) == is_fit(new) {
        return;
    }
    let root = tree.root();
    let p = tree.prefix(root);
    let value = is_fit(new).then_some("1");
    let own = format!("<{p}pageSetUpPr fitToPage=\"1\"/>");
    let Some(sheet) = tree.child(root, ns::SHEET, "sheetPr") else {
        let at = tree.open_tag(root).end;
        return patch.insert(at, format!("<{p}sheetPr>{own}</{p}sheetPr>"));
    };
    if let Some(node) = tree.child(sheet, ns::SHEET, "pageSetUpPr") {
        return patch.set_attribute(tree, node, "fitToPage", value);
    }
    match tree.inner(sheet) {
        // По схеме элемент последний.
        Some(inner) => patch.insert(inner.end, own),
        None => {
            let end = tree.span(sheet).end;
            let name = tree.qualified_name(sheet);
            patch.replace(end - 2..end, format!(">{own}</{name}>"));
        }
    }
}

fn bands(tree: &XmlTree, old: &PrintSetup, new: &PrintSetup, patch: &mut Patch) {
    if old.header == new.header && old.footer == new.footer {
        return;
    }
    let root = tree.root();
    let p = tree.prefix(root);
    let own = |name: &str, text: &str| match text {
        "" => String::new(),
        text => format!("<{p}{name}>{}</{p}{name}>", escape_text(text)),
    };
    let body = own("oddHeader", &new.header) + &own("oddFooter", &new.footer);
    let Some(list) = tree.child(root, ns::SHEET, "headerFooter") else {
        let xml = format!("<{p}headerFooter>{body}</{p}headerFooter>");
        return patch.insert(after(tree, before("headerFooter")), xml);
    };
    match tree.inner(list) {
        Some(inner) => {
            // Колонтитулы нечётных страниц стоят в элементе первыми.
            patch.insert(inner.start, body);
            for name in ["oddHeader", "oddFooter"] {
                for node in tree.children_named(list, ns::SHEET, name) {
                    patch.delete(tree.span(node));
                }
            }
        }
        None => {
            let end = tree.span(list).end;
            let name = tree.qualified_name(list);
            patch.replace(end - 2..end, format!(">{body}</{name}>"));
        }
    }
}

fn breaks(tree: &XmlTree, name: &str, lines: &BTreeSet<u32>, limit: u32, patch: &mut Patch) {
    let root = tree.root();
    let p = tree.prefix(root);
    let known = tree.child(root, ns::SHEET, name);
    let count = lines.len();
    let last = limit - 1;
    let items: String = lines
        .iter()
        .map(|line| format!("<{p}brk id=\"{line}\" max=\"{last}\" man=\"1\"/>"))
        .collect();
    let xml = match count {
        0 => String::new(),
        _ => {
            format!("<{p}{name} count=\"{count}\" manualBreakCount=\"{count}\">{items}</{p}{name}>")
        }
    };
    match known {
        Some(node) => patch.replace(tree.span(node), xml),
        None => patch.insert(after(tree, before(name)), xml),
    }
}

/// Область печати и повторяемые строки хранятся именами книги.
pub(super) fn write_names(
    file: &XlsxFile,
    workbook: &Workbook,
    tree: &XmlTree,
    patch: &mut Patch,
    added: &mut String,
) {
    let p = tree.prefix(tree.root());
    for (index, sheet) in file.sheets.iter().enumerate() {
        let Some(layout) = workbook.layout(sheet.id).filter(|_| sheet.is_worksheet) else {
            continue;
        };
        let (old, new) = (&sheet.print, &layout.print);
        let mut put = |name: &'static str, body: String| {
            for node in names(tree, index, name) {
                patch.delete(tree.span(node));
            }
            if !body.is_empty() {
                let body = escape_text(&body);
                added.push_str(&format!(
                    "<{p}definedName name=\"{name}\" localSheetId=\"{index}\">{body}</{p}definedName>"
                ));
            }
        };
        if old.areas != new.areas {
            let areas = new.areas.iter();
            let areas: Vec<String> = areas.map(|range| area(&sheet.name, *range)).collect();
            put(AREA, areas.join(","));
        }
        if (old.title_rows, old.title_columns) != (new.title_rows, new.title_columns) {
            let title = quote_sheet(&sheet.name);
            let columns = new.title_columns.map(|(first, last)| {
                format!("{title}!${}:${}", column_name(first), column_name(last))
            });
            let rows = new
                .title_rows
                .map(|(first, last)| format!("{title}!${}:${}", first + 1, last + 1));
            let parts: Vec<String> = columns.into_iter().chain(rows).collect();
            put(TITLES, parts.join(","));
        }
    }
}

fn area(sheet: &str, range: Range) -> String {
    let title = quote_sheet(sheet);
    let Range {
        start: Cell { row, column },
        end,
    } = range;
    if range.rows() == MAX_ROWS {
        return format!(
            "{title}!${}:${}",
            column_name(column),
            column_name(end.column)
        );
    }
    if range.columns() == MAX_COLUMNS {
        return format!("{title}!${}:${}", row + 1, end.row + 1);
    }
    reference(sheet, range)
}
