//! Срезы сводных: общий отбор книги и описание кнопок на листе.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};
use ro_sheets::{ChartAnchor, PivotId, Placement, Slicer, SlicerId, Workbook};

use super::{flag, number};
use crate::XlsxError;
use crate::read::drawing::EMU;
use crate::text::decode;

/// Пространство имён расширений Excel 2010.
pub(crate) const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";
/// Пространство имён среза в рисунке листа.
pub(crate) const DRAWN: &str = "http://schemas.microsoft.com/office/drawing/2010/slicer";

/// Общий отбор: поле, сводные и состояние значений.
pub(crate) struct SlicerCache {
    /// Отношение книги и часть пакета.
    pub relation: String,
    pub part: String,
    pub name: String,
    pub field: String,
    /// Номер листа в файле и имя сводной.
    pub pivots: Vec<(u32, String)>,
    /// Выбрано ли значение с этим номером и пусто ли оно.
    pub items: HashMap<usize, (bool, bool)>,
    /// Полные имена членов, выбранных в сводной по кубу.
    pub chosen: Vec<String>,
    /// Отбор обычной сводной, а не таблицы или куба.
    pub is_plain: bool,
}

impl SlicerCache {
    pub fn is_for(&self, tab: Option<u32>, pivot: &str) -> bool {
        let mut own = self.pivots.iter();
        own.any(|(home, name)| Some(*home) == tab && name == pivot)
    }
}

/// Номера листов в файле по порядку.
pub(crate) fn tabs(main: &XmlTree) -> Vec<Option<u32>> {
    let list = main.child(main.root(), ns::SHEET, "sheets");
    let nodes = list
        .into_iter()
        .flat_map(|list| main.children_named(list, ns::SHEET, "sheet"));
    nodes.map(|node| number(main, node, "sheetId")).collect()
}

pub(crate) fn caches(package: &Package, main: &str) -> Result<Vec<SlicerCache>, XlsxError> {
    let mut output = Vec::new();
    for known in package.relationships(main)? {
        if !known.is_kind("slicerCache") || !package.contains(&known.target) {
            continue;
        }
        let tree = package.xml(&known.target)?;
        let root = tree.root();
        let text = |name: &str| {
            let text = tree.attribute(root, name).unwrap_or_default();
            decode(&text).into_owned()
        };
        let child = |node: NodeId, name: &str| tree.child(node, X14, name);
        let pivots = child(root, "pivotTables").into_iter();
        let pivots = pivots.flat_map(|list| tree.elements(list));
        let pivots = pivots.filter_map(|node| {
            let name = tree.attribute(node, "name")?;
            let name = decode(&name).into_owned();
            Some((number(&tree, node, "tabId")?, name))
        });
        let cube = child(root, "data").and_then(|data| child(data, "olap"));
        let chosen = cube.and_then(|cube| child(cube, "selections"));
        let chosen = chosen.into_iter().flat_map(|list| tree.elements(list));
        let chosen = chosen.filter_map(|node| Some(decode(&tree.attribute(node, "n")?).into()));
        let table = child(root, "data").and_then(|data| child(data, "tabular"));
        let items = table.and_then(|table| child(table, "items"));
        let items = items.into_iter().flat_map(|list| tree.elements(list));
        let items = items.filter_map(|node| {
            let is_on = |name: &str| flag(&tree, node, name) == Some(true);
            Some((number(&tree, node, "x")?, (is_on("s"), is_on("nd"))))
        });
        output.push(SlicerCache {
            name: text("name"),
            field: text("sourceName"),
            pivots: pivots.collect(),
            items: items.collect(),
            chosen: chosen.collect(),
            is_plain: table.is_some(),
            relation: known.id,
            part: known.target,
        });
    }
    Ok(output)
}

/// Срезы одного листа, ещё не поставленные на место.
pub(super) struct Buttons {
    known: HashMap<String, Slicer>,
}

impl Buttons {
    /// Читает срезы, все сводные которых есть в книге.
    pub fn read(package: &Package, sheet: &str, workbook: &Workbook) -> Result<Self, XlsxError> {
        let mut known = HashMap::new();
        let relationships = package.relationships(sheet)?.into_iter();
        let parts = relationships
            .filter(|own| own.is_kind("slicer") && package.contains(&own.target))
            .map(|own| own.target);
        let parts: Vec<String> = parts.collect();
        if parts.is_empty() {
            return Ok(Self { known });
        }
        let main = package.main_part()?;
        let tabs = tabs(&package.xml(&main)?);
        let caches = caches(package, &main)?;
        for part in parts {
            let tree = package.xml(&part)?;
            for node in tree.children_named(tree.root(), X14, "slicer") {
                let text = |name: &str| Some(decode(&tree.attribute(node, name)?).into_owned());
                let (Some(name), Some(cache)) = (text("name"), text("cache")) else {
                    continue;
                };
                let Some(own) = caches.iter().find(|own| own.name == cache) else {
                    continue;
                };
                let pivots = resolve(own, &tabs, workbook);
                if !own.is_plain || pivots.is_empty() || pivots.len() != own.pivots.len() {
                    continue;
                }
                let height = number::<f64>(&tree, node, "rowHeight");
                let slicer = Slicer {
                    id: SlicerId::default(),
                    caption: text("caption").unwrap_or_else(|| name.clone()),
                    cache,
                    pivots,
                    field: own.field.clone(),
                    anchor: ChartAnchor::Sized {
                        from: Default::default(),
                        width: 0.0,
                        height: 0.0,
                    },
                    placement: Placement::default(),
                    columns: number(&tree, node, "columnCount").unwrap_or(1),
                    has_header: flag(&tree, node, "showCaption").unwrap_or(true),
                    style: text("style"),
                    row_height: height.map_or(Slicer::ROW_HEIGHT, |height| height / EMU),
                    origin: None,
                    name: name.clone(),
                };
                known.insert(name, slicer);
            }
        }
        Ok(Self { known })
    }

    /// Срез, который показывает эта привязка рисунка.
    pub fn take(&mut self, tree: &XmlTree, node: NodeId) -> Option<Slicer> {
        let own = tree.descendants_named(node, DRAWN, "slicer").next()?;
        let name = tree.attribute(own, "name")?;
        self.known.remove(decode(&name).as_ref())
    }
}

fn resolve(cache: &SlicerCache, tabs: &[Option<u32>], workbook: &Workbook) -> Vec<PivotId> {
    let find = |(tab, name): &(u32, String)| {
        let index = tabs.iter().position(|known| *known == Some(*tab))?;
        let mut pivots = workbook.layouts.get(index)?.pivots.iter();
        pivots.find(|own| own.name == *name).map(|own| own.id)
    };
    cache.pivots.iter().filter_map(find).collect()
}
