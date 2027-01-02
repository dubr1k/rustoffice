//! Запись сводных таблиц. Меняются только обновлённые сводные, их общая копия
//! данных и список копий в книге.

use std::collections::{BTreeMap, HashMap, HashSet};

use ro_calc::Value;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_i18n::Phrase;
use ro_opc::{Package, ns};
use ro_sheets::{
    LineKind, NumberFormat, PivotField, PivotForm, PivotId, PivotLine, PivotNeighbour, PivotOrder,
    PivotShow, PivotSource, PivotTable, PivotTotal, PivotValue, SharedItems, StructureChange,
    Workbook,
};

use super::cell::file_value;
use super::parts::{HEAD, append, free_part};
use super::pivot_cache::{Cache, round_time};
use super::{after, slicers, styles};
use crate::read::pivots::{NEXT, PREVIOUS, SUBTOTALS, VALUES, parts};
use crate::read::{SheetPart, number};
use crate::text::escape_marks;
use crate::{XlsxError, XlsxFile};

const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.pivotTable+xml";
/// Расширение значения сводной.
const EXTENDED: &str = "{E15A36E0-9728-4e99-A89B-3F7291B0FE68}";
const X14: &str = "http://schemas.microsoft.com/office/spreadsheetml/2009/9/main";

const NO_RECORDS: Phrase = Phrase::new(
    "сводная таблица изменилась без обновления данных",
    "a pivot table changed without refreshing its data",
);

/// Элементы книги, которые по схеме стоят до списка копий данных.
const UP_TO_CACHES: &[&str] = &[
    "sheets",
    "functionGroups",
    "externalReferences",
    "definedNames",
    "calcPr",
    "oleSize",
    "customWorkbookViews",
];

/// Части сводной, которые строятся заново. Первой стоит область.
const REBUILT: [&str; 8] = [
    "location",
    "pivotFields",
    "rowFields",
    "rowItems",
    "colFields",
    "colItems",
    "pageFields",
    "dataFields",
];

/// Свойства поля, которые знает модель. Остальные переносятся как есть.
const KNOWN: [&str; 12] = [
    "measureFilter",
    "axis",
    "name",
    "compact",
    "outline",
    "dataField",
    "showAll",
    "subtotalTop",
    "sortType",
    "defaultSubtotal",
    "multipleItemSelectionAllowed",
    "dataSourceSort",
];

/// Совпадает ли записанная сводная с задуманной. Внутренние номера и копия
/// данных не сравниваются.
pub(super) fn looks_same(a: &PivotTable, b: &PivotTable) -> bool {
    a.source == b.source && a.lock.is_some() == b.lock.is_some() && plain(a) == plain(b)
}

fn plain(own: &PivotTable) -> PivotTable {
    let mut output = PivotTable {
        id: PivotId::default(),
        cache: 0,
        records: None,
        lock: None,
        origin: None,
        source: ro_sheets::PivotSource::Outside,
        ..own.clone()
    };
    for field in &mut output.fields {
        if field.group.is_some() {
            // Пустые группы и порядок календаря файл отдельно не отмечает.
            if field.order == PivotOrder::Manual {
                field.order = PivotOrder::Ascending;
            }
            for item in &mut field.items {
                item.is_empty = false;
            }
            field.group = field.group.as_ref().map(ro_sheets::PivotGroup::tidy);
        }
        let is_date = field.is_date;
        for item in &mut field.items {
            item.value = stored(&item.value, is_date);
        }
    }
    output
}

/// Значение поля в том виде, в каком его хранит копия данных.
pub(super) fn stored(value: &Value, is_date: bool) -> Value {
    match file_value(value) {
        Value::Number(number) if is_date => Value::Number(round_time(number)),
        value => value,
    }
}

/// Сводная вместе с листом, на котором стоит.
struct Own<'a> {
    sheet: &'a SheetPart,
    new: &'a PivotTable,
    /// Прежнее описание и часть пакета.
    old: Option<(&'a PivotTable, String)>,
}

/// Записывает сводные всех листов. Правка `patch` относится к самой книге.
pub(super) fn write(
    file: &XlsxFile,
    workbook: &Workbook,
    package: &mut Package,
    tree: &XmlTree,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let before = package.reachable()?;
    let mut groups: BTreeMap<u32, Vec<Own<'_>>> = BTreeMap::new();
    let mut has_gone = workbook
        .structure()
        .iter()
        .any(|change| matches!(change, StructureChange::Delete { .. }));
    for sheet in file.sheets.iter().filter(|sheet| sheet.is_worksheet) {
        let own = parts(&file.package, &sheet.part)?;
        let wanted = workbook.layout(sheet.id).map(|layout| &layout.pivots);
        let wanted = wanted.map_or(&[][..], Vec::as_slice);
        for old in &sheet.pivots {
            if !wanted.iter().any(|new| new.origin == old.origin)
                && let Some((id, _)) = old.origin.and_then(|at| own.get(at))
            {
                package.remove_relationship(&sheet.part, id)?;
                has_gone = true;
            }
        }
        // Сводную по модели хранит часть RustOffice: Excel такой не знает.
        let wanted = wanted.iter().filter(|own| own.source != PivotSource::Model);
        for new in wanted {
            let old = sheet
                .pivots
                .iter()
                .find(|old| old.origin.is_some() && old.origin == new.origin);
            let old = old.and_then(|old| {
                let (_, part) = own.get(old.origin?)?;
                Some((old, part.clone()))
            });
            let group = groups.entry(new.cache).or_default();
            group.push(Own { sheet, new, old });
        }
    }
    groups.retain(|_, group| {
        group.iter().any(|own| {
            let is_same = |(old, _): &(&PivotTable, String)| plain(old) == plain(own.new);
            !own.old.as_ref().is_some_and(is_same)
        })
    });
    let ids = number_ids(file, package, &groups)?;
    let mut added = String::new();
    let mut used = cache_ids(tree);
    for (id, group) in &groups {
        let part = write_cache(file, workbook, package, group)?;
        let id = match part.is_known {
            true => *id,
            false => {
                let free = used.iter().max().map_or(1, |last| last.saturating_add(1));
                let id = if used.contains(id) { free } else { *id };
                used.insert(id);
                let kind = format!("{RELATIONS}/pivotCacheDefinition");
                let relation = package.add_relationship(&file.main, &kind, &part.name)?;
                let p = tree.prefix(tree.root());
                added.push_str(&format!(
                    "<{p}pivotCache cacheId=\"{id}\" xmlns:r=\"{RELATIONS}\" r:id=\"{relation}\"/>"
                ));
                id
            }
        };
        for own in group {
            write_pivot(package, own, id, &part, &ids)?;
        }
    }
    let gone = match has_gone {
        true => unused(file, workbook, package)?,
        false => Vec::new(),
    };
    for id in &gone {
        package.remove_relationship(&file.main, id)?;
    }
    list(tree, &gone, &added, patch);
    if has_gone {
        package.sweep(&before)?;
    }
    Ok(())
}

/// Номера копий данных, которые уже заняты в книге и её расширениях.
fn cache_ids(tree: &XmlTree) -> HashSet<u32> {
    let nodes = tree.descendants(tree.root());
    let nodes = nodes.filter(|node| tree.local_name(*node) == "pivotCache");
    nodes
        .filter_map(|node| number(tree, node, "cacheId"))
        .collect()
}

/// Связи книги с копиями данных, которыми больше никто не пользуется.
fn unused(
    file: &XlsxFile,
    workbook: &Workbook,
    package: &Package,
) -> Result<Vec<String>, XlsxError> {
    let main = file.main.as_str();
    let gone = slicers::dead(file, workbook)?;
    // Срез и временная шкала хранят номер копии данных, а не связь с ней.
    let is_shared = |name: &str| {
        let is_dead = gone.iter().any(|cache| cache.part == name);
        name.starts_with("xl/timelineCaches/") || name.starts_with("xl/slicerCaches/") && !is_dead
    };
    if package.part_names().any(is_shared) {
        return Ok(Vec::new());
    }
    let mut used = HashSet::new();
    for source in package.reachable()? {
        for relationship in package.relationships(&source)? {
            if source != main && relationship.is_kind("pivotCacheDefinition") {
                used.insert(relationship.target);
            }
        }
    }
    let known = package.relationships(main)?.into_iter();
    let known =
        known.filter(|own| own.is_kind("pivotCacheDefinition") && !used.contains(&own.target));
    Ok(known.map(|own| own.id).collect())
}

/// Список копий данных в самой книге.
fn list(tree: &XmlTree, gone: &[String], added: &str, patch: &mut Patch) {
    let p = tree.prefix(tree.root());
    let Some(list) = tree.child(tree.root(), ns::SHEET, "pivotCaches") else {
        if !added.is_empty() {
            let xml = format!("<{p}pivotCaches>{added}</{p}pivotCaches>");
            patch.insert(after(tree, UP_TO_CACHES), xml);
        }
        return;
    };
    let is_gone = |node: &NodeId| {
        let id = tree.attribute_ns(*node, ns::REL, "id").unwrap_or_default();
        gone.contains(&id.into_owned())
    };
    let nodes: Vec<NodeId> = tree.elements(list).collect();
    if !nodes.is_empty() && nodes.iter().all(is_gone) && added.is_empty() {
        patch.delete(tree.span(list));
        return;
    }
    for node in nodes.into_iter().filter(is_gone) {
        patch.delete(tree.span(node));
    }
    append(tree, list, added, patch);
}

/// Номера числовых форматов значений в стилях книги.
fn number_ids(
    file: &XlsxFile,
    package: &mut Package,
    groups: &BTreeMap<u32, Vec<Own<'_>>>,
) -> Result<HashMap<String, u32>, XlsxError> {
    let values = groups.values().flatten().flat_map(|own| &own.new.values);
    let codes: Vec<&str> = values
        .filter_map(|value| value.number.as_ref())
        .map(NumberFormat::code)
        .collect();
    match codes.is_empty() {
        true => Ok(HashMap::new()),
        false => styles::numbers(package, &file.main, &codes),
    }
}

/// Записанная копия данных.
struct Written {
    name: String,
    is_known: bool,
    shared: Vec<Option<SharedItems>>,
}

fn write_cache(
    file: &XlsxFile,
    workbook: &Workbook,
    package: &mut Package,
    group: &[Own<'_>],
) -> Result<Written, XlsxError> {
    let records = group.iter().find_map(|own| own.new.records.as_deref());
    let records = records.ok_or(XlsxError::Unsupported(NO_RECORDS))?;
    let fields = &group[0].new.fields;
    let date_1904 = workbook.book.settings.date_1904;
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    let shared = (0..fields.len()).map(|field| {
        let is_on = |own: &Own<'_>| {
            let axes = [&own.new.rows, &own.new.columns, &own.new.pages];
            let is_sliced = own.new.fields.get(field).is_some_and(|own| own.is_sliced);
            is_sliced || axes.iter().any(|axis| axis.contains(&field))
        };
        // Группы ссылаются на перечень дат столбца.
        let is_base = || {
            let mut groups = fields.iter().filter_map(|own| own.group.as_ref());
            groups.any(|own| same(&own.base, &fields[field].name))
        };
        let Some(column) = records.columns.get(field) else {
            let own = fields[field].group.as_ref()?;
            let mut names = records.names.iter();
            let base = names.position(|name| same(name, &own.base))?;
            return Some(SharedItems::new(
                &own.domain(&records.columns[base], date_1904),
            ));
        };
        (is_base() || group.iter().any(is_on)).then(|| SharedItems::new(column))
    });
    let cache = Cache {
        records,
        shared: shared.collect(),
        source: &group[0].new.source,
        fields,
        language: workbook.book.environment.language,
        date_1904,
    };
    // Значения сгруппированного столбца — группы, а не его даты.
    let grouped = |(field, shared): (usize, Option<SharedItems>)| {
        let own = fields.get(field).and_then(|own| own.group.as_ref());
        let column = records.columns.get(field);
        match (own, column) {
            (Some(own), Some(dates)) => Some(SharedItems::new(&own.domain(dates, date_1904))),
            _ => shared,
        }
    };
    let mut known = group.iter().filter_map(|own| own.old.as_ref());
    let known = match known.next() {
        Some((_, part)) => file.package.related(part, "pivotCacheDefinition")?,
        None => None,
    };
    let is_known = known.is_some();
    let name = match known {
        Some(name) => {
            cache.update(package, &name, workbook)?;
            name
        }
        None => cache.create(package, workbook)?,
    };
    Ok(Written {
        name,
        is_known,
        shared: (0..fields.len()).zip(cache.shared).map(grouped).collect(),
    })
}

fn write_pivot(
    package: &mut Package,
    own: &Own<'_>,
    cache: u32,
    written: &Written,
    ids: &HashMap<String, u32>,
) -> Result<(), XlsxError> {
    let mut xml = Writer {
        own: own.new,
        shared: &written.shared,
        ids,
        p: "",
        extra: HashMap::new(),
    };
    let Some((old, part)) = &own.old else {
        let part = free_part(package, "xl/pivotTables/pivotTable", "xml");
        package.add_part(&part, TYPE, xml.create(cache).into_bytes())?;
        let kind = format!("{RELATIONS}/pivotCacheDefinition");
        package.add_relationship(&part, &kind, &written.name)?;
        package.add_relationship(&own.sheet.part, &format!("{RELATIONS}/pivotTable"), &part)?;
        return Ok(());
    };
    let tree = package.xml(part)?;
    xml.p = tree.prefix(tree.root());
    xml.extra = extra(&tree, old);
    let patch = xml.change(&tree, old);
    package.patch(part, patch)?;
    Ok(())
}

/// Имя функции итога группы в файле.
fn subtotal(total: PivotTotal) -> &'static str {
    let mut known = SUBTOTALS.into_iter();
    known
        .find(|(own, _)| *own == total)
        .map_or("default", |(_, name)| name)
}

/// Свои функции итогов поля, если итоги показаны.
fn totals(field: &PivotField) -> impl Iterator<Item = &'static str> {
    let own = field.subtotals.iter().filter(|_| field.has_subtotal);
    own.map(|total| subtotal(*total))
}

/// Свойства полей, незнакомые модели, по именам столбцов.
fn extra(tree: &XmlTree, old: &PivotTable) -> HashMap<String, String> {
    let list = tree.child(tree.root(), ns::SHEET, "pivotFields");
    let nodes = list.into_iter().flat_map(|list| tree.elements(list));
    let attributes = |node: NodeId| -> String {
        let own = tree.attributes(node).into_iter();
        own.filter(|own| {
            own.namespace.is_empty()
                && !KNOWN.contains(&own.local)
                && !own.local.ends_with("Subtotal")
        })
        .map(|own| format!(" {}=\"{}\"", own.local, escape_attribute(&own.value)))
        .collect()
    };
    let fields = old.fields.iter().zip(nodes);
    fields
        .map(|(field, node)| (field.name.to_lowercase(), attributes(node)))
        .collect()
}

struct Writer<'a> {
    own: &'a PivotTable,
    shared: &'a [Option<SharedItems>],
    ids: &'a HashMap<String, u32>,
    p: &'a str,
    extra: HashMap<String, String>,
}

fn title(name: &str) -> String {
    escape_attribute(&escape_marks(name))
}

fn digit(flag: bool) -> &'static str {
    if flag { "1" } else { "0" }
}

impl Writer<'_> {
    /// Свойства корня, которые знает модель.
    fn root(&self) -> Vec<(&'static str, Option<String>)> {
        let own = self.own;
        let is_compact = own.form == PivotForm::Compact;
        let is_outline = own.form != PivotForm::Tabular;
        let caption = |text: &Option<String>| text.as_deref().map(escape_marks);
        let set = |flag: bool, default: bool| (flag != default).then(|| digit(flag).to_owned());
        vec![
            ("name", Some(escape_marks(&own.name))),
            ("rowGrandTotals", set(own.column_totals, true)),
            ("colGrandTotals", set(own.row_totals, true)),
            ("mergeItem", set(own.merges_labels, false)),
            ("customListSort", set(!own.ignores_lists, true)),
            ("dataOnRows", set(own.splits_rows(), false)),
            ("compact", set(is_compact, true)),
            ("compactData", set(is_compact, true)),
            ("outline", set(is_outline, false)),
            ("outlineData", set(is_outline, false)),
            ("rowHeaderCaption", caption(&own.captions.rows)),
            ("colHeaderCaption", caption(&own.captions.columns)),
            ("grandTotalCaption", caption(&own.captions.total)),
            ("missingCaption", caption(&own.captions.blank)),
            ("showMissing", None),
        ]
    }

    fn create(&self, cache: u32) -> String {
        let root: String = self
            .root()
            .into_iter()
            .filter_map(|(name, value)| Some((name, value?)))
            .map(|(name, value)| format!(" {name}=\"{}\"", escape_attribute(&value)))
            .collect();
        let style = self.own.style.as_deref();
        let style = style.map_or(String::new(), |name| {
            format!(" name=\"{}\"", escape_attribute(name))
        });
        format!(
            "{HEAD}<pivotTableDefinition xmlns=\"{}\"{root} cacheId=\"{cache}\" applyNumberFormats=\"0\" applyBorderFormats=\"0\" applyFontFormats=\"0\" applyPatternFormats=\"0\" applyAlignmentFormats=\"0\" applyWidthHeightFormats=\"1\" dataCaption=\"Values\" updatedVersion=\"6\" minRefreshableVersion=\"3\" useAutoFormatting=\"1\" itemPrintTitles=\"1\" createdVersion=\"6\" indent=\"0\" multipleFieldFilters=\"0\">{}<pivotTableStyleInfo{style} showRowHeaders=\"1\" showColHeaders=\"1\" showRowStripes=\"0\" showColStripes=\"0\" showLastColumn=\"1\"/>{}<extLst><ext uri=\"{{962EF5D1-5CA2-4c93-8EF4-DBF5C05439D2}}\" xmlns:x14=\"{X14}\"><x14:pivotTableDefinition hideValuesRow=\"1\"/></ext></extLst></pivotTableDefinition>",
            ns::SHEET,
            self.body(),
            crate::pivot_rules::write(self.own, self.p),
        )
    }

    fn change(&self, tree: &XmlTree, old: &PivotTable) -> Patch {
        let root = tree.root();
        let mut patch = Patch::new();
        for (name, value) in self.root() {
            patch.set_attribute(tree, root, name, value.as_deref());
        }
        let mut body = Some(self.body());
        for name in REBUILT {
            for node in tree.children_named(root, ns::SHEET, name) {
                patch.replace(tree.span(node), body.take().unwrap_or_default());
            }
        }
        // Оформление отдельных ячеек помнит номера полей и значений.
        let is_same = old.fields == self.own.fields
            && old.rows == self.own.rows
            && old.columns == self.own.columns
            && old.values == self.own.values;
        if !is_same {
            for name in ["formats", "chartFormats"] {
                for node in tree.children_named(root, ns::SHEET, name) {
                    patch.delete(tree.span(node));
                }
            }
        }
        if old.style != self.own.style {
            let style = self.own.style.as_deref();
            match tree.child(root, ns::SHEET, "pivotTableStyleInfo") {
                Some(node) => patch.set_attribute(tree, node, "name", style),
                None => {
                    let p = self.p;
                    let name = escape_attribute(style.unwrap_or_default());
                    let names = [
                        &REBUILT[..],
                        &["formats", "chartFormats", "pivotHierarchies"],
                    ];
                    let xml = format!(
                        "<{p}pivotTableStyleInfo name=\"{name}\" showRowHeaders=\"1\" showColHeaders=\"1\"/>"
                    );
                    patch.insert(after(tree, &names.concat()), xml);
                }
            }
        }
        let mut rules = Some(crate::pivot_rules::write(self.own, self.p));
        for node in tree.children_named(root, ns::SHEET, "filters") {
            patch.replace(tree.span(node), rules.take().unwrap_or_default());
        }
        if let Some(rules) = rules.filter(|own| !own.is_empty()) {
            let names = [
                &REBUILT[..],
                &["formats", "conditionalFormats", "chartFormats"],
                &["pivotHierarchies", "pivotTableStyleInfo"],
            ];
            patch.insert(after(tree, &names.concat()), rules);
        }
        patch
    }

    fn body(&self) -> String {
        let (p, own) = (self.p, self.own);
        let first = match (own.columns.is_empty(), own.values.len()) {
            (true, 2..) if !own.values_on_rows && !own.shows_values_row() => 0,
            _ => 1,
        };
        let pages = match own.pages.len() {
            0 => String::new(),
            count => format!(" rowPageCount=\"{count}\" colPageCount=\"1\""),
        };
        let mut output = format!(
            "<{p}location ref=\"{}\" firstHeaderRow=\"{first}\" firstDataRow=\"{}\" firstDataCol=\"{}\"{pages}/>",
            own.range, own.header_rows, own.label_columns,
        );
        output.push_str(&format!("<{p}pivotFields count=\"{}\">", own.fields.len()));
        for (index, field) in own.fields.iter().enumerate() {
            output.push_str(&self.field(index, field));
        }
        output.push_str(&format!("</{p}pivotFields>"));
        let (on_rows, on_columns) = (own.splits_rows(), own.splits_columns());
        let fields = |axis: &[usize]| axis.iter().map(|field| *field as i64).collect::<Vec<_>>();
        let (mut rows, mut columns) = (fields(&own.rows), fields(&own.columns));
        if on_rows {
            rows.push(VALUES);
        }
        if on_columns {
            columns.push(VALUES);
        }
        self.axis("rowFields", &rows, &mut output);
        self.lines("rowItems", &own.row_lines, on_rows, &mut output);
        self.axis("colFields", &columns, &mut output);
        self.lines("colItems", &own.column_lines, on_columns, &mut output);
        self.pages(&mut output);
        self.values(&mut output);
        output
    }

    fn axis(&self, name: &str, axis: &[i64], output: &mut String) {
        if axis.is_empty() {
            return;
        }
        let p = self.p;
        let fields: String = axis
            .iter()
            .map(|field| format!("<{p}field x=\"{field}\"/>"))
            .collect();
        output.push_str(&format!(
            "<{p}{name} count=\"{}\">{fields}</{p}{name}>",
            axis.len()
        ));
    }

    fn field(&self, index: usize, field: &PivotField) -> String {
        let (p, own) = (self.p, self.own);
        let axis = [
            (&own.rows, "axisRow"),
            (&own.columns, "axisCol"),
            (&own.pages, "axisPage"),
        ];
        let mut axes = axis.iter().filter(|(axis, _)| axis.contains(&index));
        let axis = axes.next().map(|(_, name)| *name);
        let mut output = format!("<{p}pivotField");
        let mut set = |name: &str, value: &str| output.push_str(&format!(" {name}=\"{value}\""));
        if let Some(caption) = &field.caption {
            set("name", &title(caption));
        }
        if let Some(axis) = axis {
            set("axis", axis);
        }
        if own.values.iter().any(|value| value.field == index) {
            set("dataField", "1");
        }
        if own.form != PivotForm::Compact {
            set("compact", "0");
        }
        if own.form == PivotForm::Tabular {
            set("outline", "0");
        }
        set("showAll", "0");
        let is_single =
            |field: &PivotField| field.items.iter().filter(|item| !item.is_hidden).count() == 1;
        if axis == Some("axisPage") && field.is_filtered() && !is_single(field) {
            set("multipleItemSelectionAllowed", "1");
        }
        match field.order {
            PivotOrder::Manual => {}
            PivotOrder::Ascending if field.group.is_some() => {}
            PivotOrder::Ascending
            | PivotOrder::ByValue {
                descending: false, ..
            } => set("sortType", "ascending"),
            PivotOrder::Descending
            | PivotOrder::ByValue {
                descending: true, ..
            } => set("sortType", "descending"),
        }
        if field.rule.as_ref().is_some_and(|own| own.value().is_some()) {
            set("measureFilter", "1");
        }
        if !field.has_subtotal {
            set("defaultSubtotal", "0");
        }
        if field.subtotal_below {
            set("subtotalTop", "0");
        }
        for name in totals(field) {
            set(&format!("{name}Subtotal"), "1");
        }
        match self.extra.get(&field.name.to_lowercase()) {
            Some(extra) => output.push_str(extra),
            // Вычисляемое поле Excel пускает только в значения.
            None if field.formula.is_some() => {
                output.push_str(" dragToRow=\"0\" dragToCol=\"0\" dragToPage=\"0\"");
            }
            None => {}
        }
        let mut inner = String::new();
        if axis.is_some() || field.is_sliced {
            self.items(index, field, axis == Some("axisPage"), &mut inner);
        }
        if let PivotOrder::ByValue { value, .. } = field.order {
            inner.push_str(&format!(
                "<{p}autoSortScope><{p}pivotArea dataOnly=\"0\" outline=\"0\" fieldPosition=\"0\"><{p}references count=\"1\"><{p}reference field=\"4294967294\" count=\"1\" selected=\"0\"><{p}x v=\"{value}\"/></{p}reference></{p}references></{p}pivotArea></{p}autoSortScope>"
            ));
        }
        if field.repeats_label {
            inner.push_str(&format!(
                "<{p}extLst><{p}ext uri=\"{{2946ED86-A175-432a-8AC1-64E0C546D7DE}}\" xmlns:x14=\"{X14}\"><x14:pivotField fillDownLabels=\"1\"/></{p}ext></{p}extLst>"
            ));
        }
        match inner.is_empty() {
            true => output + "/>",
            false => output + &format!(">{inner}</{p}pivotField>"),
        }
    }

    fn items(&self, index: usize, field: &PivotField, is_page: bool, output: &mut String) {
        let p = self.p;
        // Единственное выбранное значение фильтра названо в самом фильтре.
        let has_choice = is_page && self.choice(field).is_some();
        let own: Vec<&str> = totals(field).collect();
        let has_default = field.has_subtotal && own.is_empty();
        let count = field.items.len() + own.len() + usize::from(has_default);
        output.push_str(&format!("<{p}items count=\"{count}\">"));
        let shared = self.shared.get(index).and_then(Option::as_ref);
        for item in &field.items {
            output.push_str(&format!("<{p}item"));
            if let Some(caption) = &item.caption {
                output.push_str(&format!(" n=\"{}\"", title(caption)));
            }
            if item.is_hidden && !has_choice {
                output.push_str(" h=\"1\"");
            }
            if item.is_collapsed {
                output.push_str(" sd=\"0\"");
            }
            let place = shared.and_then(|shared| shared.place(&item.value));
            output.push_str(&format!(" x=\"{}\"/>", place.unwrap_or_default()));
        }
        for name in has_default.then_some("default").into_iter().chain(own) {
            output.push_str(&format!("<{p}item t=\"{name}\"/>"));
        }
        output.push_str(&format!("</{p}items>"));
    }

    /// Номер единственного выбранного значения фильтра.
    fn choice(&self, field: &PivotField) -> Option<usize> {
        let items = field.items.iter().enumerate();
        let mut shown = items.filter(|(_, item)| !item.is_hidden);
        let (first, _) = shown.next()?;
        (shown.next().is_none() && field.items.len() > 1).then_some(first)
    }

    fn lines(&self, name: &str, lines: &[PivotLine], has_values: bool, output: &mut String) {
        if lines.is_empty() {
            return;
        }
        let p = self.p;
        output.push_str(&format!("<{p}{name} count=\"{}\">", lines.len()));
        let mut before: Vec<usize> = Vec::new();
        for line in lines {
            let mut path = line.path.clone();
            let kind = match line.kind {
                LineKind::Item => String::new(),
                LineKind::Subtotal => {
                    let name = line.total.map_or("default", subtotal);
                    format!(" t=\"{name}\"")
                }
                LineKind::Grand => " t=\"grand\"".to_owned(),
            };
            match line.kind {
                LineKind::Grand => path = vec![0],
                LineKind::Item if has_values && !line.is_title => path.push(line.value),
                _ => {}
            }
            let same = before.iter().zip(&path).take_while(|(a, b)| a == b).count();
            let repeated = match line.kind {
                LineKind::Grand => 0,
                _ => same.min(path.len().saturating_sub(1)),
            };
            output.push_str(&format!("<{p}i{kind}"));
            if repeated > 0 {
                output.push_str(&format!(" r=\"{repeated}\""));
            }
            if line.value > 0 {
                output.push_str(&format!(" i=\"{}\"", line.value));
            }
            let own: String = path[repeated..]
                .iter()
                .map(|item| match item {
                    0 => format!("<{p}x/>"),
                    item => format!("<{p}x v=\"{item}\"/>"),
                })
                .collect();
            match own.is_empty() {
                true => output.push_str("/>"),
                false => output.push_str(&format!(">{own}</{p}i>")),
            }
            before = path;
        }
        output.push_str(&format!("</{p}{name}>"));
    }

    fn pages(&self, output: &mut String) {
        let (p, own) = (self.p, self.own);
        if own.pages.is_empty() {
            return;
        }
        output.push_str(&format!("<{p}pageFields count=\"{}\">", own.pages.len()));
        for index in &own.pages {
            let choice = self.choice(&own.fields[*index]);
            let choice = choice.map_or(String::new(), |item| format!(" item=\"{item}\""));
            output.push_str(&format!(
                "<{p}pageField fld=\"{index}\"{choice} hier=\"-1\"/>"
            ));
        }
        output.push_str(&format!("</{p}pageFields>"));
    }

    /// Номера базового поля и его значения.
    fn base(&self, value: &PivotValue) -> (usize, usize) {
        let Some(base) = value.base.as_ref().filter(|_| value.show.needs_base()) else {
            return (0, 0);
        };
        let wanted = base.field.to_lowercase();
        let mut fields = self.own.fields.iter();
        let Some(field) = fields.position(|own| own.name.to_lowercase() == wanted) else {
            return (0, 0);
        };
        let item = match &base.item {
            _ if !value.show.needs_item() => 0,
            PivotNeighbour::Previous => PREVIOUS,
            PivotNeighbour::Next => NEXT,
            PivotNeighbour::Item(value) => {
                let wanted = SharedItems::new(std::slice::from_ref(value));
                let mut items = self.own.fields[field].items.iter();
                let found = items.position(|own| wanted.place(&own.value).is_some());
                found.unwrap_or_default()
            }
        };
        (field, item)
    }

    fn values(&self, output: &mut String) {
        let (p, own) = (self.p, self.own);
        if own.values.is_empty() {
            return;
        }
        output.push_str(&format!("<{p}dataFields count=\"{}\">", own.values.len()));
        for value in &own.values {
            output.push_str(&format!(
                "<{p}dataField name=\"{}\" fld=\"{}\"",
                title(&value.name),
                value.field
            ));
            if value.total != PivotTotal::Sum {
                output.push_str(&format!(" subtotal=\"{}\"", value.total.name()));
            }
            if value.show != PivotShow::Value && !value.show.is_extended() {
                output.push_str(&format!(" showDataAs=\"{}\"", value.show.name()));
            }
            let (field, item) = self.base(value);
            output.push_str(&format!(" baseField=\"{field}\" baseItem=\"{item}\""));
            let known = value.number.as_ref();
            let id = match known {
                Some(number) => self.ids.get(number.code()).copied(),
                None => value.show.is_percentage().then_some(10),
            };
            if let Some(id) = id {
                output.push_str(&format!(" numFmtId=\"{id}\""));
            }
            if value.show.is_extended() {
                output.push_str(&format!(
                    "><{p}extLst><{p}ext uri=\"{EXTENDED}\" xmlns:x14=\"{X14}\"><x14:dataField pivotShowAs=\"{}\"/></{p}ext></{p}extLst></{p}dataField>",
                    value.show.name()
                ));
            } else {
                output.push_str("/>");
            }
        }
        output.push_str(&format!("</{p}dataFields>"));
    }
}
