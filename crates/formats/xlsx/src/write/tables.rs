//! Запись таблиц изменившегося листа. В прежней части меняется только то, что
//! изменила правка: формулы столбцов, отбор и незнакомые свойства остаются.

use std::collections::HashSet;

use ro_calc::syntax::{self, Expr, PrintStyle, RefStyle, print};
use ro_calc::{Cell, CellKey, Table, TableChange, follow_tables};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_i18n::Language;
use ro_opc::{Package, ns};
use ro_sheets::{ColumnTotal, SheetTable, TableLook, Workbook};

use super::parts::{HEAD, append, free_part};
use super::{UP_TO_DRAWING, after};
use crate::XlsxError;
use crate::read::number;
use crate::read::tables::parts;
use crate::text::escape_marks;

const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.table+xml";

/// Элементы листа между рисунками и списком таблиц.
const AFTER_DRAWING: &[&str] = &[
    "drawing",
    "legacyDrawing",
    "legacyDrawingHF",
    "drawingHF",
    "picture",
    "oleObjects",
    "controls",
    "webPublishItems",
];

/// Порядок элементов таблицы.
const UP_TO_COLUMNS: &[&str] = &["autoFilter", "sortState", "tableColumns"];

/// Лист исходного файла и его таблицы.
pub(super) struct Sheet<'a> {
    pub part: &'a str,
    pub tree: &'a XmlTree,
    pub known: &'a [SheetTable],
}

/// Совпадает ли записанная таблица с задуманной. Номер в файле не важен.
pub(super) fn looks_same(a: &SheetTable, b: &SheetTable) -> bool {
    let look = |own: &SheetTable| TableLook {
        origin: None,
        ..own.look.clone()
    };
    let place = |own: &SheetTable| {
        let own = &own.table;
        (
            own.range,
            own.has_header,
            own.has_totals,
            own.columns.clone(),
        )
    };
    look(a) == look(b) && place(a) == place(b)
}

impl Sheet<'_> {
    /// `patch` — правка самого листа: в нём список таблиц. `cells` —
    /// изменённые ячейки: итог столбца записан и в ячейке, и в таблице.
    pub fn write(
        &self,
        package: &mut Package,
        workbook: &Workbook,
        wanted: &[SheetTable],
        cells: &HashSet<CellKey>,
        patch: &mut Patch,
    ) -> Result<Vec<TableChange>, XlsxError> {
        let (before, own) = (package.reachable()?, parts(package, self.part)?);
        let mut moved = Vec::new();
        let mut gone = Vec::new();
        for old in self.known {
            let Some((id, part)) = old.look.origin.and_then(|at| own.get(at)) else {
                continue;
            };
            let new = wanted.iter().find(|new| new.look.origin == old.look.origin);
            if new.is_none_or(|new| new.table != old.table) {
                moved.push(TableChange {
                    old: old.table.clone(),
                    new: new.map(|new| new.table.clone()),
                });
            }
            let Some(new) = new else {
                gone.push(id.clone());
                continue;
            };
            let has_new_totals = new.table.has_totals
                && cells.iter().any(|key| {
                    key.sheet == new.table.sheet
                        && key.cell.row == new.table.range.end.row
                        && new.table.range.contains(key.cell)
                });
            if new != old || has_new_totals {
                let file = package.xml(part)?;
                let patch = change(&file, old, new, workbook);
                package.patch(part, patch)?;
            }
        }
        let mut added = String::new();
        let p = self.tree.prefix(self.tree.root());
        for new in wanted.iter().filter(|new| new.look.origin.is_none()) {
            let part = free_part(package, "xl/tables/table", "xml");
            let body = create(new, free_id(package)?, workbook);
            package.add_part(&part, TYPE, body.into_bytes())?;
            let id = package.add_relationship(self.part, &format!("{RELATIONS}/table"), &part)?;
            added.push_str(&format!(
                "<{p}tablePart xmlns:r=\"{RELATIONS}\" r:id=\"{id}\"/>"
            ));
        }
        for id in &gone {
            package.remove_relationship(self.part, id)?;
        }
        if !gone.is_empty() {
            package.sweep(&before)?;
        }
        list(self.tree, &gone, &added, patch);
        Ok(moved)
    }
}

/// Список таблиц в самом листе.
fn list(tree: &XmlTree, gone: &[String], added: &str, patch: &mut Patch) {
    if gone.is_empty() && added.is_empty() {
        return;
    }
    let p = tree.prefix(tree.root());
    let Some(list) = tree.child(tree.root(), ns::SHEET, "tableParts") else {
        let names = [UP_TO_DRAWING, AFTER_DRAWING].concat();
        let count = added.matches("tablePart ").count();
        let xml = format!("<{p}tableParts count=\"{count}\">{added}</{p}tableParts>");
        patch.insert(after(tree, &names), xml);
        return;
    };
    let kept: String = tree
        .elements(list)
        .filter(|node| {
            let id = tree.attribute_ns(*node, ns::REL, "id").unwrap_or_default();
            !gone.contains(&id.into_owned())
        })
        .map(|node| tree.raw(node))
        .collect();
    let xml = match kept.is_empty() && added.is_empty() {
        true => String::new(),
        false => {
            let count = kept.matches("tablePart ").count() + added.matches("tablePart ").count();
            format!("<{p}tableParts count=\"{count}\">{kept}{added}</{p}tableParts>")
        }
    };
    patch.replace(tree.span(list), xml);
}

/// Номер таблицы в книге не повторяется.
fn free_id(package: &Package) -> Result<u32, XlsxError> {
    let mut last = 0;
    for part in all(package) {
        let tree = package.xml(&part)?;
        last = last.max(number::<u32>(&tree, tree.root(), "id").unwrap_or(0));
    }
    Ok(last.saturating_add(1))
}

fn all(package: &Package) -> Vec<String> {
    let names = package.part_names();
    let own = names.filter(|name| name.starts_with("xl/tables/") && name.ends_with(".xml"));
    own.map(str::to_owned).collect()
}

fn parse(text: &str) -> Option<Expr> {
    let text = format!("={}", text.trim_start_matches('='));
    syntax::parse(&text, Language::English, RefStyle::A1, Cell::default()).ok()
}

/// Область отбора: таблица без строки итогов.
fn filtered(table: &Table) -> String {
    let mut range = table.range;
    range.end.row -= u32::from(table.has_totals);
    range.to_string()
}

fn title(name: &str) -> String {
    escape_attribute(&escape_marks(name))
}

/// Свойства итога столбца: функция, подпись и своя формула.
struct Total {
    function: Option<String>,
    label: Option<String>,
    formula: Option<String>,
}

fn total(workbook: &Workbook, table: &Table, index: usize) -> Total {
    let mut output = Total {
        function: None,
        label: None,
        formula: None,
    };
    match workbook.column_total(table, index) {
        ColumnTotal::Empty => {}
        ColumnTotal::Label(text) => output.label = Some(text),
        ColumnTotal::Kind(kind) => output.function = Some(kind.name().to_owned()),
        ColumnTotal::Custom(text) => {
            output.function = Some("custom".to_owned());
            let expr = parse(&text);
            output.formula = Some(expr.map_or(text, |expr| print(&expr, PrintStyle::file())));
        }
    }
    output
}

fn change(tree: &XmlTree, old: &SheetTable, new: &SheetTable, workbook: &Workbook) -> Patch {
    let root = tree.root();
    let mut patch = Patch::new();
    let (was, now) = (&old.table, &new.table);
    if was.name != now.name {
        patch.set_attribute(tree, root, "name", Some(&now.name));
        patch.set_attribute(tree, root, "displayName", Some(&now.name));
    }
    if was.range != now.range {
        patch.set_attribute(tree, root, "ref", Some(&now.range.to_string()));
    }
    if was.has_totals != now.has_totals {
        let (count, shown) = match now.has_totals {
            true => (Some("1"), None),
            false => (None, Some("0")),
        };
        patch.set_attribute(tree, root, "totalsRowCount", count);
        patch.set_attribute(tree, root, "totalsRowShown", shown);
    }
    if filtered(was) != filtered(now) {
        if let Some(node) = tree.child(root, ns::SHEET, "autoFilter") {
            patch.set_attribute(tree, node, "ref", Some(&filtered(now)));
            let count = now.columns.len();
            for column in tree.children_named(node, ns::SHEET, "filterColumn") {
                if number::<usize>(tree, column, "colId").is_some_and(|id| id >= count) {
                    patch.delete(tree.span(column));
                }
            }
        }
        // Порядок строк остался, но описан он для прежней области.
        if let Some(node) = tree.child(root, ns::SHEET, "sortState") {
            patch.delete(tree.span(node));
        }
    }
    columns(tree, new, workbook, &mut patch);
    let style = |look: &TableLook| TableLook {
        name: String::new(),
        ..look.clone()
    };
    if style(&old.look) != style(&new.look) {
        let info = tree.child(root, ns::SHEET, "tableStyleInfo");
        let xml = style_info(&new.look, tree.prefix(root));
        match info {
            Some(node) => patch.replace(tree.span(node), xml),
            None => patch.insert(after(tree, UP_TO_COLUMNS), xml),
        }
    }
    patch
}

fn columns(tree: &XmlTree, new: &SheetTable, workbook: &Workbook, patch: &mut Patch) {
    let table = &new.table;
    let Some(list) = tree.child(tree.root(), ns::SHEET, "tableColumns") else {
        return;
    };
    let nodes: Vec<NodeId> = tree
        .children_named(list, ns::SHEET, "tableColumn")
        .collect();
    let p = tree.prefix(list);
    for (index, node) in nodes.iter().enumerate() {
        let Some(column) = table.columns.get(index) else {
            patch.delete(tree.span(*node));
            continue;
        };
        let known = tree.attribute(*node, "name").unwrap_or_default();
        if crate::text::decode(&known) != column.name {
            patch.set_attribute(tree, *node, "name", Some(&escape_marks(&column.name)));
        }
        let own = total(workbook, table, index);
        set_total(tree, *node, &own, patch);
    }
    let mut id = nodes
        .iter()
        .filter_map(|node| number::<u32>(tree, *node, "id"))
        .max()
        .unwrap_or(0);
    let mut added = String::new();
    for index in nodes.len()..table.columns.len() {
        id = id.saturating_add(1);
        added.push_str(&column(p, id, table, index, workbook));
    }
    append(tree, list, &added, patch);
    if nodes.len() != table.columns.len() {
        patch.set_attribute(tree, list, "count", Some(&table.columns.len().to_string()));
    }
}

fn set_total(tree: &XmlTree, node: NodeId, own: &Total, patch: &mut Patch) {
    let mut set = |name: &str, value: Option<&str>| {
        let known = tree.attribute(node, name).filter(|known| known != "none");
        let known = known.map(|known| crate::text::decode(&known).into_owned());
        if known.as_deref() != value {
            patch.set_attribute(tree, node, name, value.map(escape_marks).as_deref());
        }
    };
    set("totalsRowFunction", own.function.as_deref());
    set("totalsRowLabel", own.label.as_deref());
    let known = tree.child(node, ns::SHEET, "totalsRowFormula");
    let p = tree.prefix(node);
    let xml = own.formula.as_ref().map(|text| {
        let text = escape_text(text);
        format!("<{p}totalsRowFormula>{text}</{p}totalsRowFormula>")
    });
    match (known, xml) {
        (Some(known), Some(xml)) => {
            let text = tree.text(known);
            let is_same = |own: &String| *own == *text;
            if !own.formula.as_ref().is_some_and(is_same) {
                patch.replace(tree.span(known), xml);
            }
        }
        (Some(known), None) => patch.delete(tree.span(known)),
        (None, Some(xml)) => {
            // По схеме формула итога стоит сразу за формулой столбца.
            match tree.child(node, ns::SHEET, "calculatedColumnFormula") {
                Some(formula) => patch.insert(tree.span(formula).end, xml),
                None => match tree.inner(node) {
                    Some(inner) => patch.insert(inner.start, xml),
                    None => append(tree, node, &xml, patch),
                },
            }
        }
        (None, None) => {}
    }
}

fn column(p: &str, id: u32, table: &Table, index: usize, workbook: &Workbook) -> String {
    let name = table.columns.get(index).map_or("", |column| &column.name);
    let own = total(workbook, table, index);
    let mut output = format!("<{p}tableColumn id=\"{id}\" name=\"{}\"", title(name));
    if let Some(label) = &own.label {
        output.push_str(&format!(" totalsRowLabel=\"{}\"", title(label)));
    }
    if let Some(function) = &own.function {
        output.push_str(&format!(" totalsRowFunction=\"{function}\""));
    }
    match &own.formula {
        Some(text) => output.push_str(&format!(
            "><{p}totalsRowFormula>{}</{p}totalsRowFormula></{p}tableColumn>",
            escape_text(text)
        )),
        None => output.push_str("/>"),
    }
    output
}

fn style_info(look: &TableLook, p: &str) -> String {
    let name = look.style.as_ref();
    let name = name.map(|name| format!(" name=\"{}\"", escape_attribute(name)));
    format!(
        "<{p}tableStyleInfo{} showFirstColumn=\"{}\" showLastColumn=\"{}\" showRowStripes=\"{}\" showColumnStripes=\"{}\"/>",
        name.unwrap_or_default(),
        u8::from(look.first_column),
        u8::from(look.last_column),
        u8::from(look.banded_rows),
        u8::from(look.banded_columns),
    )
}

fn create(new: &SheetTable, id: u32, workbook: &Workbook) -> String {
    let SheetTable { table, look } = new;
    let name = escape_attribute(&table.name);
    let totals = match table.has_totals {
        true => "totalsRowCount=\"1\"",
        false => "totalsRowShown=\"0\"",
    };
    let filter = match look.has_filter {
        true => format!("<autoFilter ref=\"{}\"/>", filtered(table)),
        false => String::new(),
    };
    let columns: String = (0..table.columns.len())
        .map(|index| column("", index as u32 + 1, table, index, workbook))
        .collect();
    format!(
        "{HEAD}<table xmlns=\"{}\" id=\"{id}\" name=\"{name}\" displayName=\"{name}\" ref=\"{}\" {totals}>{filter}<tableColumns count=\"{}\">{columns}</tableColumns>{}</table>",
        ns::SHEET,
        table.range,
        table.columns.len(),
        style_info(look, ""),
    )
}

/// Обновляет формулы столбцов во всех таблицах книги и источники сводных
/// таблиц. Формула, которая ссылалась на исчезнувшую таблицу или столбец, из
/// описания уходит: в самих ячейках она остаётся.
pub(super) fn follow(
    package: &mut Package,
    workbook: &Workbook,
    changes: &[TableChange],
) -> Result<(), XlsxError> {
    if changes.is_empty() {
        return Ok(());
    }
    for part in all(package) {
        let tree = package.xml(&part)?;
        // Имя таблицы в части уже новое, а формулы ещё прежние.
        let own = tree.attribute(tree.root(), "displayName");
        let own = own.unwrap_or_default();
        let mut news = changes.iter();
        let home = news.find(|change| change.new.as_ref().is_some_and(|new| new.name == own));
        let home = home.map_or(&*own, |change| change.old.name.as_str());
        let mut patch = Patch::new();
        for node in tree.descendants(tree.root()) {
            if tree.local_name(node) != "calculatedColumnFormula" {
                continue;
            }
            let Some(known) = parse(&tree.text(node)) else {
                continue;
            };
            match follow_tables(&known, changes, home) {
                Some(expr) if expr == known => {}
                Some(expr) => {
                    let text = escape_text(&print(&expr, PrintStyle::file()));
                    if let Some(inner) = tree.inner(node) {
                        patch.replace(inner, text);
                    }
                }
                None => patch.delete(tree.span(node)),
            }
        }
        package.patch(&part, patch)?;
    }
    sources(package, workbook, changes)
}

/// Сводная таблица помнит имя таблицы, по которой построена.
fn sources(
    package: &mut Package,
    workbook: &Workbook,
    changes: &[TableChange],
) -> Result<(), XlsxError> {
    let names = package.part_names();
    let caches = names.filter(|name| name.starts_with("xl/pivotCache/pivotCacheDefinition"));
    let caches: Vec<String> = caches.map(str::to_owned).collect();
    for part in caches {
        let tree = package.xml(&part)?;
        let mut patch = Patch::new();
        for node in tree.descendants(tree.root()) {
            if tree.local_name(node) != "worksheetSource" {
                continue;
            }
            let Some(name) = tree.attribute(node, "name") else {
                continue;
            };
            let mut known = changes.iter();
            let Some(change) = known.find(|change| change.old.name == name) else {
                continue;
            };
            if let Some(new) = &change.new {
                if new.name != change.old.name {
                    patch.set_attribute(&tree, node, "name", Some(&new.name));
                }
                continue;
            }
            // Источником становятся те же ячейки.
            let sheet = workbook.book.sheet(change.old.sheet);
            // Прежний атрибут заменяется вместе с пробелом перед ним.
            let place = format!(
                " ref=\"{}\" sheet=\"{}\"",
                change.old.range,
                escape_attribute(sheet.map_or("", |sheet| &sheet.name)),
            );
            let mut attributes = tree.attributes(node).into_iter();
            if let Some(own) = attributes.find(|own| own.local == "name") {
                patch.replace(own.full_range, place);
            }
        }
        package.patch(&part, patch)?;
    }
    Ok(())
}
