//! Параметры печати листа и служебные имена с областью печати.

use std::collections::BTreeSet;

use ro_calc::{MAX_COLUMNS, MAX_ROWS, Range};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_sheets::{PrintScale, PrintSetup};

use super::{flag, number};

pub(crate) const AREA: &str = "_xlnm.Print_Area";
pub(crate) const TITLES: &str = "_xlnm.Print_Titles";
pub(crate) const MARGINS: [&str; 6] = ["left", "right", "top", "bottom", "header", "footer"];

/// `book` — часть с листами книги, `index` — номер листа в ней.
pub(crate) fn read(book: &XmlTree, tree: &XmlTree, index: usize) -> PrintSetup {
    let mut setup = PrintSetup::default();
    let root = tree.root();
    let child = |name| tree.child(root, ns::SHEET, name);
    if let Some(node) = child("pageMargins") {
        for (value, name) in setup.margins.iter_mut().zip(MARGINS) {
            let own = number::<f64>(tree, node, name);
            *value = own
                .filter(|own| (0.0..=50.0).contains(own))
                .unwrap_or(*value);
        }
    }
    let is_fit = child("sheetPr")
        .and_then(|node| tree.child(node, ns::SHEET, "pageSetUpPr"))
        .and_then(|node| flag(tree, node, "fitToPage"))
        == Some(true);
    let page = child("pageSetup");
    let count = |name| page.and_then(|node| number::<u32>(tree, node, name));
    if let Some(node) = page {
        // Без номера бумаги Excel печатает на Letter.
        setup.paper = number(tree, node, "paperSize").unwrap_or(1);
        setup.is_landscape = tree.attribute(node, "orientation").as_deref() == Some("landscape");
        setup.goes_across = tree.attribute(node, "pageOrder").as_deref() == Some("overThenDown");
    }
    let scale = count("scale").unwrap_or(100);
    setup.scale = match is_fit {
        true => PrintScale::Fit {
            wide: count("fitToWidth").unwrap_or(1).min(32_767),
            tall: count("fitToHeight").unwrap_or(1).min(32_767),
        },
        false => PrintScale::Percent(scale.clamp(10, 400)),
    };
    if let Some(node) = child("printOptions") {
        let is_on = |name| flag(tree, node, name) == Some(true);
        setup.is_centered = [is_on("horizontalCentered"), is_on("verticalCentered")];
        setup.has_grid = is_on("gridLines") && flag(tree, node, "gridLinesSet") != Some(false);
        setup.has_headings = is_on("headings");
    }
    if let Some(node) = child("headerFooter") {
        let band = |name| {
            let node = tree.child(node, ns::SHEET, name);
            node.map(|node| tree.text(node).to_string())
        };
        setup.header = band("oddHeader").unwrap_or_default();
        setup.footer = band("oddFooter").unwrap_or_default();
    }
    setup.row_breaks = breaks(tree, child("rowBreaks"), MAX_ROWS);
    setup.column_breaks = breaks(tree, child("colBreaks"), MAX_COLUMNS);
    if let Some(node) = names(book, index, AREA).next() {
        setup.areas = ranges(&book.text(node)).unwrap_or_default();
    }
    if let Some(node) = names(book, index, TITLES).next() {
        for range in ranges(&book.text(node)).unwrap_or_default() {
            if range.columns() == MAX_COLUMNS {
                setup.title_rows = Some((range.start.row, range.end.row));
            } else if range.rows() == MAX_ROWS {
                setup.title_columns = Some((range.start.column, range.end.column));
            }
        }
    }
    setup
}

/// Разрывы, которые поставил автор. Остальные Excel считает сам.
fn breaks(tree: &XmlTree, list: Option<NodeId>, limit: u32) -> BTreeSet<u32> {
    let nodes = list.into_iter();
    let nodes = nodes.flat_map(|list| tree.children_named(list, ns::SHEET, "brk"));
    nodes
        .filter(|node| flag(tree, *node, "man") == Some(true))
        .filter_map(|node| number::<u32>(tree, node, "id"))
        .filter(|line| (1..limit).contains(line))
        .take(PrintSetup::MAX_BREAKS)
        .collect()
}

/// Записи служебного имени для листа с этим номером.
pub(crate) fn names<'a>(
    tree: &'a XmlTree,
    index: usize,
    name: &'a str,
) -> impl Iterator<Item = NodeId> + 'a {
    tree.child(tree.root(), ns::SHEET, "definedNames")
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SHEET, "definedName"))
        .filter(move |node| {
            tree.attribute(*node, "name")
                .is_some_and(|own| own.eq_ignore_ascii_case(name))
                && number::<usize>(tree, *node, "localSheetId") == Some(index)
        })
}

/// Области через запятую. `None` — вместо области стоит формула, её вычисляет
/// только Excel.
fn ranges(text: &str) -> Option<Vec<Range>> {
    let mut parts = vec![String::new()];
    let mut is_quoted = false;
    for symbol in text.trim().chars() {
        is_quoted ^= symbol == '\'';
        match (symbol, parts.last_mut()) {
            (',', _) if !is_quoted => parts.push(String::new()),
            (_, Some(part)) => part.push(symbol),
            _ => {}
        }
    }
    let range = |part: &String| {
        let own = part.rsplit_once('!').map_or(part.as_str(), |(_, own)| own);
        Range::parse(own.trim())
    };
    parts.iter().map(range).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn area_names_are_read() {
        let found = ranges("'План, 2026'!$A$1:$C$9,'План, 2026'!$E:$F").unwrap();
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].to_string(), "A1:C9");
        assert_eq!(found[1].rows(), MAX_ROWS);
        assert!(ranges("OFFSET(Лист1!$A$1,0,0,5,5)").is_none());
    }
}
