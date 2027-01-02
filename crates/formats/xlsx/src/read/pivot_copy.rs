//! Копия данных сводной, сохранённая в файле. По ней сводная перестраивается,
//! когда самого источника в книге нет.

use std::sync::Arc;

use ro_calc::Value;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};
use ro_sheets::PivotRecords;

use super::pivots::value;
use super::{flag, number};

/// Больше ячеек копии в память не берём, сводная остаётся закрытой.
const MAX_CELLS: usize = 5_000_000;

/// Столбец копии: общие значения, на которые ссылаются записи.
struct Column {
    shared: Vec<Value>,
    values: Vec<Value>,
}

/// Записи копии `part`. У данных куба и у копии без записей их нет.
pub(super) fn read(package: &Package, part: &str, date_1904: bool) -> Option<Arc<PivotRecords>> {
    let cache = package.xml(part).ok()?;
    let root = cache.root();
    if cache.child(root, ns::SHEET, "cacheHierarchies").is_some() {
        return None;
    }
    let list = cache.child(root, ns::SHEET, "cacheFields")?;
    let fields: Vec<NodeId> = cache
        .children_named(list, ns::SHEET, "cacheField")
        .collect();
    let is_stored = |node: &NodeId| flag(&cache, *node, "databaseField") != Some(false);
    let count = fields.iter().take_while(|node| is_stored(node)).count();
    // Группы и вычисляемые поля стоят после столбцов источника.
    if count == 0 || fields[count..].iter().any(is_stored) {
        return None;
    }
    let rows = number::<usize>(&cache, root, "recordCount").unwrap_or(0);
    if rows.saturating_mul(count) > MAX_CELLS {
        return None;
    }
    let records = package.related(part, "pivotCacheRecords").ok()??;
    let tree = package.xml(&records).ok()?;
    let shared = |node: NodeId| cache.child(node, ns::SHEET, "sharedItems");
    let mut columns: Vec<Column> = fields[..count]
        .iter()
        .map(|node| {
            let items = shared(*node)
                .into_iter()
                .flat_map(|own| cache.elements(own));
            Column {
                shared: items.map(|own| value(&cache, own, date_1904)).collect(),
                values: Vec::with_capacity(rows),
            }
        })
        .collect();
    for record in tree.children_named(tree.root(), ns::SHEET, "r") {
        let mut cells = tree.elements(record);
        for column in &mut columns {
            let own = cell(&tree, cells.next()?, &column.shared, date_1904)?;
            column.values.push(own);
        }
        if cells.next().is_some() || columns[0].values.len().saturating_mul(count) > MAX_CELLS {
            return None;
        }
    }
    if columns[0].values.is_empty() {
        return None;
    }
    let name = |node: &NodeId| {
        let name = cache.attribute(*node, "name").unwrap_or_default();
        crate::text::decode(&name).into_owned()
    };
    let is_date = |node: &NodeId| {
        shared(*node).is_some_and(|own| {
            let has = |name: &str| flag(&cache, own, name) == Some(true);
            has("containsDate") && !has("containsMixedTypes")
        })
    };
    Some(Arc::new(PivotRecords {
        names: fields[..count].iter().map(name).collect(),
        dates: fields[..count].iter().map(is_date).collect(),
        columns: columns.into_iter().map(|own| own.values).collect(),
    }))
}

/// Значение записи. `x` — номер общего значения.
fn cell(tree: &XmlTree, node: NodeId, shared: &[Value], date_1904: bool) -> Option<Value> {
    match tree.local_name(node) {
        "x" => shared.get(number::<usize>(tree, node, "v")?).cloned(),
        _ => Some(value(tree, node, date_1904)),
    }
}
