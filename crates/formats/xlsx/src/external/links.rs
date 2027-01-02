//! Связь таблицы на листе с запросом в самом Excel: подключение, `queryTable` и
//! скрытое имя `ExternalData_1`.
//!
//! При записи связь ставится заново, а при открытии снимается, если её
//! написал RustOffice и Excel в ней ничего не менял. Поэтому внутри программы
//! такая таблица обычная: её можно править, а лист — удалить. Связь, которую
//! Excel дополнил своими настройками, остаётся нетронутой.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::{Package, ns};
use ro_sheets::{DataSources, QueryLoad};

use super::mashup::{Fill, describe};
use crate::XlsxError;
use crate::read::number;
use crate::read::tables::parts as table_parts;
use crate::write::after;

const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const CONNECTIONS: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.connections+xml";
const QUERY_TABLE: &str =
    "application/vnd.openxmlformats-officedocument.spreadsheetml.queryTable+xml";
const AREA: &str = "ExternalData_";

/// Таблица, найденная в пакете.
struct Place {
    /// Номер листа по порядку и его имя.
    sheet: usize,
    title: String,
    part: String,
    tree: XmlTree,
}

impl Place {
    fn is_bound(&self) -> bool {
        let kind = self.tree.attribute(self.tree.root(), "tableType");
        kind.is_some_and(|kind| kind != "worksheet")
    }

    /// Номера и имена столбцов, как они записаны в файле.
    fn columns(&self) -> Option<Vec<(NodeId, u32, String)>> {
        let list = self
            .tree
            .child(self.tree.root(), ns::SHEET, "tableColumns")?;
        self.tree
            .children_named(list, ns::SHEET, "tableColumn")
            .map(|node| {
                let id = number(&self.tree, node, "id")?;
                let name = self.tree.attribute(node, "name")?.into_owned();
                Some((node, id, name))
            })
            .collect()
    }

    /// Данные с заголовком, но без строки итогов.
    fn range(&self) -> Option<ro_calc::Range> {
        let root = self.tree.root();
        if number::<u32>(&self.tree, root, "headerRowCount") == Some(0) {
            return None;
        }
        let mut range = ro_calc::Range::parse(&self.tree.attribute(root, "ref")?)?;
        let totals = number::<u32>(&self.tree, root, "totalsRowCount").unwrap_or(0);
        range.end.row = range.end.row.checked_sub(totals)?;
        (range.end.row > range.start.row).then_some(range)
    }
}

fn find(package: &Package, main: &str, table: &str) -> Result<Option<Place>, XlsxError> {
    let tree = package.xml(main)?;
    let Some(list) = tree.child(tree.root(), ns::SHEET, "sheets") else {
        return Ok(None);
    };
    let known = package.relationships(main)?;
    for (sheet, node) in tree.children_named(list, ns::SHEET, "sheet").enumerate() {
        let id = tree.attribute_ns(node, ns::REL, "id");
        let Some(own) = known.iter().find(|own| Some(&*own.id) == id.as_deref()) else {
            continue;
        };
        for (_, part) in table_parts(package, &own.target)? {
            let own = package.xml(&part)?;
            let name = own.attribute(own.root(), "displayName");
            if name.is_some_and(|name| name.to_lowercase() == table.to_lowercase()) {
                return Ok(Some(Place {
                    sheet,
                    title: tree
                        .attribute(node, "name")
                        .unwrap_or_default()
                        .into_owned(),
                    part,
                    tree: own,
                }));
            }
        }
    }
    Ok(None)
}

/// Имя запроса в строке подключения. Простое имя Excel пишет без кавычек.
fn location(query: &str) -> String {
    let is_simple = query
        .chars()
        .all(|own| own.is_ascii_alphanumeric() || own == '_');
    if is_simple {
        query.to_owned()
    } else {
        format!("\"{}\"", query.replace('"', "\"\""))
    }
}

fn connection(id: u32, title: &str, query: &str) -> String {
    let source = format!(
        "Provider=Microsoft.Mashup.OleDb.1;Data Source=$Workbook$;Location={};\
         Extended Properties=\"\"",
        location(query)
    );
    let command = format!("SELECT * FROM [{}]", query.replace(']', "]]"));
    format!(
        "<connection id=\"{id}\" keepAlive=\"1\" name=\"{}\" description=\"{}\" type=\"5\" \
         refreshedVersion=\"8\" background=\"1\" saveData=\"1\"><dbPr connection=\"{}\" \
         command=\"{}\"/></connection>",
        escape_attribute(title),
        escape_attribute(&format!(
            "Connection to the '{query}' query in the workbook."
        )),
        escape_attribute(&source),
        escape_attribute(&command)
    )
}

fn query_table(area: &str, connection: u32, columns: &[(NodeId, u32, String)]) -> String {
    let fields: String = columns
        .iter()
        .enumerate()
        .map(|(at, (_, id, name))| {
            format!(
                "<queryTableField id=\"{}\" name=\"{}\" tableColumnId=\"{id}\"/>",
                at + 1,
                escape_attribute(name)
            )
        })
        .collect();
    format!(
        "{HEADER}<queryTable xmlns=\"{}\" name=\"{}\" connectionId=\"{connection}\" \
         autoFormatId=\"16\" applyNumberFormats=\"0\" applyBorderFormats=\"0\" \
         applyFontFormats=\"0\" applyPatternFormats=\"0\" applyAlignmentFormats=\"0\" \
         applyWidthHeightFormats=\"0\"><queryTableRefresh nextId=\"{}\">\
         <queryTableFields count=\"{}\">{fields}</queryTableFields></queryTableRefresh>\
         </queryTable>",
        ns::SHEET,
        escape_attribute(area),
        columns.len() + 1,
        columns.len()
    )
}

/// Ставит связь всем загруженным запросам, у которых её нет.
pub(crate) fn attach(
    package: &mut Package,
    main: &str,
    sources: &DataSources,
) -> Result<(), XlsxError> {
    let mut fills = Vec::new();
    for load in &sources.loads {
        if !sources.queries.iter().any(|own| own.name == load.query) {
            continue;
        }
        if let Some(place) = find(package, main, &load.table)?
            && !place.is_bound()
            && let Some(fill) = bind(package, main, load, &place)?
        {
            fills.push((load.query.clone(), Some(fill)));
        }
    }
    describe(package, main, &fills)
}

fn bind(
    package: &mut Package,
    main: &str,
    load: &QueryLoad,
    place: &Place,
) -> Result<Option<Fill>, XlsxError> {
    let (Some(columns), Some(range)) = (place.columns(), place.range()) else {
        return Ok(None);
    };
    let id = add_connection(package, main, &load.query)?;
    let tree = package.xml(main)?;
    let list = tree.child(tree.root(), ns::SHEET, "definedNames");
    let taken = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SHEET, "definedName"))
        .filter_map(|node| {
            let name = tree.attribute(node, "name")?;
            name.strip_prefix(AREA)?.parse::<u32>().ok()
        })
        .max()
        .unwrap_or(0);
    let area = format!("{AREA}{}", taken.saturating_add(1));
    let corner =
        |cell: ro_calc::Cell| format!("${}${}", ro_calc::column_name(cell.column), cell.row + 1);
    let prefix = tree.prefix(tree.root());
    let name = format!(
        "<{prefix}definedName name=\"{area}\" localSheetId=\"{}\" hidden=\"1\">{}</{prefix}definedName>",
        place.sheet,
        escape_text(&format!(
            "{}!{}:{}",
            ro_calc::syntax::quote_sheet(&place.title),
            corner(range.start),
            corner(range.end)
        ))
    );
    let mut patch = Patch::new();
    match list.and_then(|list| tree.inner(list)) {
        Some(inner) => patch.insert(inner.end, name),
        None => {
            if let Some(list) = list {
                patch.delete(tree.span(list));
            }
            patch.insert(
                after(&tree, &["sheets", "functionGroups", "externalReferences"]),
                format!("<{prefix}definedNames>{name}</{prefix}definedNames>"),
            );
        }
    }
    package.patch(main, patch)?;

    let part = package.free_name("xl/queryTables/queryTable", "xml");
    let xml = query_table(&area, id, &columns);
    package.add_part(&part, QUERY_TABLE, xml.into_bytes())?;
    package.add_relationship(&place.part, &format!("{}/queryTable", ns::REL), &part)?;
    let mut patch = Patch::new();
    let root = place.tree.root();
    patch.set_attribute(&place.tree, root, "tableType", Some("queryTable"));
    for (at, (node, id, _)) in columns.iter().enumerate() {
        let (id, field) = (id.to_string(), (at + 1).to_string());
        patch.set_attribute(&place.tree, *node, "uniqueName", Some(&id));
        patch.set_attribute(&place.tree, *node, "queryTableFieldId", Some(&field));
    }
    package.patch(&place.part, patch)?;
    Ok(Some(Fill {
        table: load.table.clone(),
        columns: columns
            .iter()
            .map(|(_, _, name)| crate::text::decode(name).into_owned())
            .collect(),
        rows: range.end.row - range.start.row,
    }))
}

fn add_connection(package: &mut Package, main: &str, query: &str) -> Result<u32, XlsxError> {
    let title = format!("Query - {query}");
    let Some(part) = package.related(main, "connections")? else {
        let part = package.free_name("xl/connections", "xml");
        // Обычное имя этой части без номера.
        let part = match package.contains("xl/connections.xml") {
            true => part,
            false => "xl/connections.xml".to_owned(),
        };
        let xml = format!(
            "{HEADER}<connections xmlns=\"{}\">{}</connections>",
            ns::SHEET,
            connection(1, &title, query)
        );
        package.add_part(&part, CONNECTIONS, xml.into_bytes())?;
        package.add_relationship(main, &format!("{}/connections", ns::REL), &part)?;
        return Ok(1);
    };
    let tree = package.xml(&part)?;
    let root = tree.root();
    let known: Vec<(u32, String)> = tree
        .children_named(root, ns::SHEET, "connection")
        .map(|node| {
            let name = tree.attribute(node, "name").unwrap_or_default();
            (number(&tree, node, "id").unwrap_or(0), name.to_lowercase())
        })
        .collect();
    let id = known.iter().map(|(id, _)| *id).max().unwrap_or(0) + 1;
    let is_taken = |title: &str| known.iter().any(|(_, own)| *own == title.to_lowercase());
    let title = match is_taken(&title) {
        false => title,
        true => (1..)
            .map(|number: u32| format!("{title} ({number})"))
            .find(|title| !is_taken(title))
            .unwrap_or(title),
    };
    // Элемент без префикса получает пространство имён сам.
    let mut xml = connection(id, &title, query);
    if !tree.prefix(root).is_empty() {
        xml = xml.replacen(
            "<connection ",
            &format!("<connection xmlns=\"{}\" ", ns::SHEET),
            1,
        );
    }
    let mut patch = Patch::new();
    match tree.inner(root) {
        Some(inner) => patch.insert(inner.end, xml),
        None => {
            let (name, end) = (tree.qualified_name(root), tree.span(root).end);
            patch.replace(end - 2..end, format!(">{xml}</{name}>"));
        }
    }
    package.patch(&part, patch)?;
    Ok(id)
}

/// Копия пакета без связей, которые написал RustOffice. `None` — снимать нечего.
pub(crate) fn detached(package: &Package, main: &str) -> Result<Option<Package>, XlsxError> {
    let (_, loads) = super::analysis::read(package, main)?;
    let mut output: Option<Package> = None;
    let mut fills = Vec::new();
    for load in &loads {
        let own = output.as_ref().unwrap_or(package);
        let Some(clean) = unbound(own, main, load)? else {
            continue;
        };
        output = Some(clean);
        fills.push((load.query.clone(), None));
    }
    if let Some(output) = &mut output {
        describe(output, main, &fills)?;
    }
    Ok(output)
}

fn unbound(package: &Package, main: &str, load: &QueryLoad) -> Result<Option<Package>, XlsxError> {
    let Some(place) = find(package, main, &load.table)?.filter(Place::is_bound) else {
        return Ok(None);
    };
    let (Some(columns), Some(part), Some(connections)) = (
        place.columns(),
        package.related(&place.part, "queryTable")?,
        package.related(main, "connections")?,
    ) else {
        return Ok(None);
    };
    let tree = package.xml(&part)?;
    let root = tree.root();
    let (Some(area), Some(id)) = (
        tree.attribute(root, "name"),
        number::<u32>(&tree, root, "connectionId"),
    ) else {
        return Ok(None);
    };
    // Любое отличие означает, что связь уже принадлежит Excel.
    if package.part(&part)? != query_table(&area, id, &columns).as_bytes() {
        return Ok(None);
    }
    let list = package.xml(&connections)?;
    let all: Vec<NodeId> = list
        .children_named(list.root(), ns::SHEET, "connection")
        .collect();
    let own = all
        .iter()
        .find(|node| number::<u32>(&list, **node, "id") == Some(id));
    let Some(own) = own.copied() else {
        return Ok(None);
    };
    let title = list.attribute(own, "name").unwrap_or_default();
    if list.raw(own) != connection(id, &title, &load.query) {
        return Ok(None);
    }

    let mut output = package.clone();
    output.remove_part(&place.part, &part)?;
    let mut patch = Patch::new();
    patch.set_attribute(&place.tree, place.tree.root(), "tableType", None);
    for (node, ..) in &columns {
        patch.set_attribute(&place.tree, *node, "uniqueName", None);
        patch.set_attribute(&place.tree, *node, "queryTableFieldId", None);
    }
    output.patch(&place.part, patch)?;
    if all.len() == 1 {
        output.remove_part(main, &connections)?;
    } else {
        let mut patch = Patch::new();
        patch.delete(list.span(own));
        output.patch(&connections, patch)?;
    }
    let tree = output.xml(main)?;
    if let Some(names) = tree.child(tree.root(), ns::SHEET, "definedNames") {
        let all: Vec<NodeId> = tree
            .children_named(names, ns::SHEET, "definedName")
            .collect();
        let own = all.iter().find(|node| {
            tree.attribute(**node, "name").as_deref() == Some(&*area)
                && number::<usize>(&tree, **node, "localSheetId") == Some(place.sheet)
        });
        if let Some(own) = own {
            let mut patch = Patch::new();
            patch.delete(tree.span(if all.len() == 1 { names } else { *own }));
            output.patch(main, patch)?;
        }
    }
    Ok(Some(output))
}
