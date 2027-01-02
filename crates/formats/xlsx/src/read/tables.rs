//! Таблицы листа: место, столбцы и вид.

use ro_calc::{Range, Table, TableColumn};
use ro_codecs::xml::XmlTree;
use ro_opc::{Package, ns};
use ro_sheets::{SheetTable, TableLook, ThemeColors, Workbook};

use ro_drawing::Theme;

use super::{SheetPart, flag, number};
use crate::XlsxError;

/// Части таблиц листа по порядку отношений: номер отношения и имя части.
pub(crate) fn parts(package: &Package, sheet: &str) -> Result<Vec<(String, String)>, XlsxError> {
    let known = package.relationships(sheet)?.into_iter();
    let own = known.filter(|known| known.is_kind("table") && package.contains(&known.target));
    Ok(own.map(|known| (known.id, known.target)).collect())
}

/// Цвета темы для стилей таблиц. Недостающие берутся из темы Office.
pub(super) fn colors(theme: &Theme) -> ThemeColors {
    let known = ThemeColors::default();
    let mut accents = known.accents;
    for (index, color) in accents.iter_mut().enumerate() {
        let own = theme.named(&format!("accent{}", index + 1));
        *color = own.unwrap_or(*color);
    }
    ThemeColors {
        dark: theme.named("dk1").unwrap_or(known.dark),
        light: theme.named("lt1").unwrap_or(known.light),
        accents,
    }
}

/// Номера таблиц, к которым привязаны срезы. Срез помнит номер столбца,
/// поэтому строение такой таблицы не меняется.
pub(super) fn sliced(package: &Package) -> Result<Vec<u32>, XlsxError> {
    let names = package.part_names();
    let caches =
        names.filter(|name| name.starts_with("xl/slicerCaches/") && name.ends_with(".xml"));
    let mut output = Vec::new();
    for name in caches {
        let tree = package.xml(name)?;
        for node in tree.descendants(tree.root()) {
            if tree.local_name(node) == "tableSlicerCache" {
                output.extend(number::<u32>(&tree, node, "tableId"));
            }
        }
    }
    Ok(output)
}

/// Добавляет таблицы в книгу и возвращает их для сравнения при записи.
pub(super) fn load(
    package: &Package,
    sheet: &SheetPart,
    sliced: &[u32],
    workbook: &mut Workbook,
) -> Result<Vec<SheetTable>, XlsxError> {
    let mut output = Vec::new();
    for (index, (_, part)) in parts(package, &sheet.part)?.iter().enumerate() {
        let tree = package.xml(part)?;
        let Some(mut own) = read(&tree, sheet, index) else {
            continue;
        };
        let id = number::<u32>(&tree, tree.root(), "id");
        own.look.is_linked |= id.is_some_and(|id| sliced.contains(&id));
        workbook.book.add_table(own.table.clone());
        output.push(own);
    }
    let mut layouts = workbook.layouts.iter_mut();
    if let Some(layout) = layouts.find(|layout| layout.id == sheet.id) {
        layout.tables = output.iter().map(|own| own.look.clone()).collect();
    }
    Ok(output)
}

fn read(tree: &XmlTree, sheet: &SheetPart, index: usize) -> Option<SheetTable> {
    let root = tree.root();
    let range = Range::parse(&tree.attribute(root, "ref")?)?;
    let name = tree
        .attribute(root, "displayName")
        .or_else(|| tree.attribute(root, "name"))?
        .into_owned();
    let columns = tree.child(root, ns::SHEET, "tableColumns").map(|node| {
        tree.children_named(node, ns::SHEET, "tableColumn")
            .filter_map(|column| tree.attribute(column, "name"))
            .map(|name| TableColumn {
                name: crate::text::decode(&name).into_owned(),
            })
            .collect()
    });
    let kind = tree.attribute(root, "tableType");
    let info = tree.child(root, ns::SHEET, "tableStyleInfo");
    let shows = |name: &str| info.and_then(|info| flag(tree, info, name)) == Some(true);
    let look = TableLook {
        name: name.clone(),
        style: info.and_then(|info| tree.attribute(info, "name").map(|name| name.into_owned())),
        first_column: shows("showFirstColumn"),
        last_column: shows("showLastColumn"),
        banded_rows: shows("showRowStripes"),
        banded_columns: shows("showColumnStripes"),
        has_filter: tree.child(root, ns::SHEET, "autoFilter").is_some(),
        is_linked: kind.is_some_and(|kind| kind != "worksheet"),
        origin: Some(index),
    };
    let table = Table {
        name,
        sheet: sheet.id,
        range,
        columns: columns.unwrap_or_default(),
        has_header: number::<u32>(tree, root, "headerRowCount").unwrap_or(1) > 0,
        has_totals: number::<u32>(tree, root, "totalsRowCount").unwrap_or(0) > 0,
        is_filtered: tree
            .child(root, ns::SHEET, "autoFilter")
            .is_some_and(|node| tree.child(node, ns::SHEET, "filterColumn").is_some()),
    };
    Some(SheetTable { table, look })
}
