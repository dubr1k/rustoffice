//! Сводные таблицы листа. То, что приложение не умеет пересчитать, читается
//! с причиной, по которой сводная остаётся прежней.

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use ro_calc::datetime::OFFSET_1904;
use ro_calc::{Range, SheetId, Value};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::{Language, Phrase};
use ro_opc::{Package, ns};
use ro_sheets::{
    DatePart, GroupBy, LineKind, NumberFormat, NumberSteps, PivotBase, PivotCaptions, PivotField,
    PivotForm, PivotGroup, PivotId, PivotItem, PivotLine, PivotNeighbour, PivotOrder, PivotRecords,
    PivotShow, PivotSource, PivotTable, PivotTotal, PivotValue, Workbook,
};

use super::pivot_cube::{self, Timeline};
use super::slicers::{self, SlicerCache};
use super::{SheetPart, flag, number, pivot_copy, related, styles};
use crate::XlsxError;

/// Номер поля, под которым на оси стоят сами значения.
pub(crate) const VALUES: i64 = -2;
/// Тот же номер в ссылке на область сводной.
const VALUES_REFERENCE: &str = "4294967294";

const OUTSIDE: Phrase = Phrase::new(
    "сводная по данным вне книги, она остаётся как есть",
    "a pivot table on data outside the workbook, it stays as it is",
);
/// Вместо номера значения: предыдущая и следующая группа.
pub(crate) const PREVIOUS: usize = 1_048_828;
pub(crate) const NEXT: usize = 1_048_829;
/// Свои функции итогов групп: так их называют строки и атрибуты поля.
pub(crate) const SUBTOTALS: [(PivotTotal, &str); 11] = [
    (PivotTotal::Sum, "sum"),
    (PivotTotal::Count, "countA"),
    (PivotTotal::Average, "avg"),
    (PivotTotal::Max, "max"),
    (PivotTotal::Min, "min"),
    (PivotTotal::Product, "product"),
    (PivotTotal::Numbers, "count"),
    (PivotTotal::Deviation, "stdDev"),
    (PivotTotal::DeviationAll, "stdDevP"),
    (PivotTotal::Variance, "var"),
    (PivotTotal::VarianceAll, "varP"),
];

/// Функция итога группы по её имени в строке готовой области.
fn subtotal(name: &str) -> Option<PivotTotal> {
    let mut known = SUBTOTALS.into_iter();
    known.find(|(_, own)| *own == name).map(|(total, _)| total)
}

const CUBE: Phrase = Phrase::new(
    "сводную по модели Power Pivot меняет только Excel, в RustOffice можно построить такую же",
    "only Excel changes a pivot table on the Power Pivot model, RustOffice can build the same one",
);
const GROUPED: Phrase = Phrase::new(
    "сводная с группировкой или вычисляемым полем, она остаётся как есть",
    "a pivot table with grouping or a calculated field, it stays as it is",
);
const FILTERED: Phrase = Phrase::new(
    "сводная с отбором по условию или значению, она остаётся как есть",
    "a pivot table with a label or value filter, it stays as it is",
);
const SHOWN: Phrase = Phrase::new(
    "сводная с дополнительным вычислением в значениях, она остаётся как есть",
    "a pivot table with a value calculation, it stays as it is",
);
const TIMED: Phrase = Phrase::new(
    "сводная связана с временной шкалой, она остаётся как есть",
    "a pivot table linked to a timeline, it stays as it is",
);
const SPECIAL: Phrase = Phrase::new(
    "сводная с особой расстановкой или оформлением, она остаётся как есть",
    "a pivot table with a special layout or formatting, it stays as it is",
);

/// Части сводных листа по порядку отношений.
pub(crate) fn parts(package: &Package, sheet: &str) -> Result<Vec<(String, String)>, XlsxError> {
    let known = package.relationships(sheet)?.into_iter();
    let own = known.filter(|known| known.is_kind("pivotTable") && package.contains(&known.target));
    Ok(own.map(|known| (known.id, known.target)).collect())
}

/// Поле копии данных: имя, общие значения и что мешает его пересчитать.
pub(crate) struct CacheField {
    name: String,
    pub items: Vec<Value>,
    is_date: bool,
    lock: Option<Phrase>,
    group: Option<PivotGroup>,
    formula: Option<String>,
}

/// Срезы и временные шкалы книги и номер листа сводной.
type Linked<'a> = (&'a [SlicerCache], &'a [Timeline], Option<u32>);

struct Reader<'a> {
    tree: &'a XmlTree,
    fields: Vec<CacheField>,
    codes: &'a HashMap<u32, String>,
    /// Отборы срезов, подключённых к этой сводной.
    slicers: Vec<&'a SlicerCache>,
    lock: Option<Phrase>,
}

/// Добавляет сводные всех листов в книгу.
pub(super) fn load(
    package: &Package,
    main: &str,
    sheets: &[SheetPart],
    workbook: &mut Workbook,
) -> Result<(), XlsxError> {
    let mut codes = None;
    let mut next = 0;
    let timelines = pivot_cube::timelines(package)?;
    let mut copies: HashMap<String, Option<Arc<PivotRecords>>> = HashMap::new();
    let slicers = slicers::caches(package, main)?;
    let tabs = slicers::tabs(&package.xml(main)?);
    for (sheet, tab) in sheets.iter().zip(tabs) {
        if !sheet.is_worksheet {
            continue;
        }
        let mut found = Vec::new();
        for (index, (_, part)) in parts(package, &sheet.part)?.iter().enumerate() {
            if codes.is_none() {
                let tree = related(package, main, "styles")?;
                codes = Some(tree.map(|tree| styles::codes(&tree)).unwrap_or_default());
            }
            let Some(cache) = related(package, part, "pivotCacheDefinition")? else {
                continue;
            };
            let tree = package.xml(part)?;
            let copy = match source(&cache, workbook, sheets) {
                PivotSource::Outside => {
                    let name = package.related(part, "pivotCacheDefinition")?;
                    let name = name.unwrap_or_default();
                    let date_1904 = workbook.book.settings.date_1904;
                    let read = || pivot_copy::read(package, &name, date_1904);
                    copies.entry(name.clone()).or_insert_with(read).clone()
                }
                _ => None,
            };
            let codes = codes.as_ref().into_iter();
            for codes in codes {
                let linked = (slicers.as_slice(), timelines.as_slice(), tab);
                let read = read(
                    &tree,
                    &cache,
                    (codes, linked),
                    (workbook, sheets),
                    copy.clone(),
                );
                found.extend(read.map(|pivot| PivotTable {
                    lock: pivot.lock.or_else(|| {
                        let mut own = timelines.iter().filter(|own| own.is_for(tab, &pivot.name));
                        own.any(|own| own.is_active).then_some(TIMED)
                    }),
                    id: PivotId(next),
                    origin: Some(index),
                    ..pivot
                }));
                next += 1;
            }
        }
        let mut layouts = workbook.layouts.iter_mut();
        if let Some(layout) = layouts.find(|layout| layout.id == sheet.id) {
            layout.pivots = found;
        }
    }
    workbook.publish_pivots();
    Ok(())
}

fn read(
    tree: &XmlTree,
    cache: &XmlTree,
    (codes, (slicers, timelines, tab)): (&HashMap<u32, String>, Linked<'_>),
    (workbook, sheets): (&Workbook, &[SheetPart]),
    copy: Option<Arc<PivotRecords>>,
) -> Option<PivotTable> {
    let root = tree.root();
    let name = tree.attribute(root, "name")?;
    let name = crate::text::decode(&name);
    let slicers = slicers.iter().filter(|own| own.is_for(tab, &name));
    let slicers: Vec<&SlicerCache> = slicers.collect();
    let location = tree.child(root, ns::SHEET, "location")?;
    let range = Range::parse(&tree.attribute(location, "ref")?)?;
    let source = source(cache, workbook, sheets);
    let timelines = timelines.iter().filter(|own| own.is_for(tab, &name));
    let cube = pivot_cube::read(tree, cache, &slicers, &timelines.collect::<Vec<_>>());
    let mut reader = Reader {
        tree,
        fields: cache_fields(cache, workbook.book.settings.date_1904),
        codes,
        slicers,
        lock: match (&cube, source == PivotSource::Outside && copy.is_none()) {
            (Some(_), _) => Some(CUBE),
            (None, true) => Some(OUTSIDE),
            (None, false) => None,
        },
    };
    let text = |name: &str| {
        let text = tree.attribute(root, name)?;
        Some(crate::text::decode(&text).into_owned())
    };
    let shows = |name: &str| flag(tree, root, name).unwrap_or(true);
    let style = tree.child(root, ns::SHEET, "pivotTableStyleInfo");
    let mut output = PivotTable {
        id: PivotId::default(),
        name: text("name")?,
        cache: number(tree, root, "cacheId")?,
        source,
        fields: Vec::new(),
        rows: Vec::new(),
        columns: Vec::new(),
        pages: Vec::new(),
        values: reader.values(),
        values_on_rows: false,
        form: PivotForm::Compact,
        indent: number(tree, root, "indent").unwrap_or(1),
        merges_labels: flag(tree, root, "mergeItem") == Some(true),
        is_classic: flag(tree, root, "gridDropZones") == Some(true),
        values_row: !hides_values_row(tree),
        ignores_lists: flag(tree, root, "customListSort") == Some(false),
        fits_columns: flag(tree, root, "useAutoFormatting") == Some(true),
        // Правый столбец итогов выключает colGrandTotals, нижнюю строку —
        // rowGrandTotals. Так ведут себя книги, сохранённые Excel.
        row_totals: shows("colGrandTotals"),
        column_totals: shows("rowGrandTotals"),
        style: style.and_then(|node| tree.attribute(node, "name").map(|name| name.into_owned())),
        captions: PivotCaptions {
            rows: text("rowHeaderCaption"),
            columns: text("colHeaderCaption"),
            total: text("grandTotalCaption"),
            // Excel пишет английское имя по умолчанию и показывает своё.
            blank: blank_caption(tree, cube.is_some()),
            error: text("errorCaption").filter(|_| flag(tree, root, "showError") == Some(true)),
            values: text("dataCaption").filter(|own| !own.is_empty() && own != "Values"),
        },
        range,
        header_rows: number(tree, location, "firstDataRow")?,
        label_columns: number(tree, location, "firstDataCol")?,
        row_lines: Vec::new(),
        column_lines: Vec::new(),
        records: copy,
        lock: None,
        origin: None,
        area: None,
        cube: cube.clone(),
    };
    let has_values = |axis: &[i64]| axis.contains(&VALUES);
    let (rows, columns) = (reader.axis("rowFields"), reader.axis("colFields"));
    // Значения стоят только внутренним уровнем одной из осей.
    let is_last = |axis: &[i64]| {
        let place = axis.iter().position(|field| *field == VALUES);
        place.is_none_or(|at| at + 1 == axis.len())
    };
    let is_several = output.values.len() > 1;
    output.values_on_rows = has_values(&rows) && is_several;
    let is_usual = match is_several {
        true => has_values(&rows) != has_values(&columns),
        false => !has_values(&rows) && !has_values(&columns),
    };
    if !is_usual || !is_last(&rows) || !is_last(&columns) {
        reader.note(SPECIAL);
    }
    let count = reader.fields.len();
    let own = |axis: Vec<i64>| -> Vec<usize> {
        let fields = axis
            .into_iter()
            .filter_map(|field| usize::try_from(field).ok());
        fields.filter(|field| *field < count).collect()
    };
    (output.rows, output.columns) = (own(rows), own(columns));
    if reader.slicers.iter().any(|own| !own.is_plain) {
        reader.note(SPECIAL);
    }
    let pages = reader.pages();
    output.pages = pages.iter().map(|(field, _)| *field).collect();
    reader.pivot_fields(&mut output, &pages);
    reader.bases(&mut output);
    output.row_lines = reader.lines("rowItems", false);
    output.column_lines = reader.lines("colItems", output.splits_columns());
    if output.splits_rows() {
        mark_titles(&mut output);
    }
    if output.cube.is_none() && !crate::pivot_rules::read(tree, &mut output) {
        reader.note(FILTERED);
    }
    reader.check(&output, location);
    mark_idle(&mut output);
    output.lock = reader.lock;
    Some(output)
}

/// Что стоит на месте пустого итога. При выключенном показе пустых Excel пишет
/// ноль, а в сводной по модели оставляет ячейку пустой.
pub(super) fn blank_caption(tree: &XmlTree, is_cube: bool) -> Option<String> {
    let root = tree.root();
    if flag(tree, root, "showMissing") == Some(false) {
        return (!is_cube).then(|| "0".to_owned());
    }
    let own = tree.attribute(root, "missingCaption")?;
    Some(crate::text::decode(&own).into_owned()).filter(|own| !own.is_empty())
}

/// Скрыта ли строка «Значения». Об этом говорит только расширение Excel 2010.
fn hides_values_row(tree: &XmlTree) -> bool {
    let mut nodes = tree.descendants(tree.root());
    nodes.any(|own| {
        tree.local_name(own) == "pivotTableDefinition"
            && flag(tree, own, "hideValuesRow") == Some(true)
    })
}

/// У строк с несколькими значениями последний номер — само значение. Без него
/// это заголовок группы.
fn mark_titles(output: &mut PivotTable) {
    let (fields, rows) = (&output.fields, &output.rows);
    for line in &mut output.row_lines {
        if line.kind != LineKind::Item {
            continue;
        }
        // Под свёрнутой группой идут сразу её значения.
        let folded = line.path.iter().zip(rows).position(|(item, field)| {
            let item = fields.get(*field).and_then(|own| own.items.get(*item));
            item.is_some_and(|own| own.is_collapsed)
        });
        let depth = folded.map_or(rows.len(), |at| at + 1);
        if line.path.len() > depth {
            line.path.truncate(depth);
        } else {
            line.is_title = true;
        }
    }
}

/// Группы дат без записей. Файл перечисляет все месяцы, а занятые видны только
/// по строкам и столбцам готовой области.
fn mark_idle(output: &mut PivotTable) {
    let sides = [
        (&output.rows, &output.row_lines),
        (&output.columns, &output.column_lines),
    ];
    let mut idle: Vec<(usize, usize)> = Vec::new();
    for (axis, lines) in sides {
        for (depth, field) in axis.iter().enumerate() {
            let own = output.fields.get(*field);
            let Some(own) = own.filter(|own| own.group.is_some()) else {
                continue;
            };
            let used: HashSet<usize> = lines
                .iter()
                .filter_map(|line| line.path.get(depth).copied())
                .collect();
            let all = 0..own.items.len();
            idle.extend(all.filter(|at| !used.contains(at)).map(|at| (*field, at)));
        }
    }
    for (field, item) in idle {
        output.fields[field].items[item].is_empty = true;
    }
}

/// Откуда взяты данные.
fn source(cache: &XmlTree, workbook: &Workbook, sheets: &[SheetPart]) -> PivotSource {
    let found = || {
        let node = cache.path(cache.root(), ns::SHEET, &["cacheSource", "worksheetSource"])?;
        if cache.attribute_ns(node, ns::REL, "id").is_some() {
            return None;
        }
        if let Some(name) = cache.attribute(node, "name") {
            if let Some(table) = workbook.book.table(&name) {
                return Some(PivotSource::Table(table.name.clone()));
            }
            // Ячейки ещё не загружены, поэтому область имени здесь не считается.
            let wanted = name.to_lowercase();
            let mut names = workbook.book.names().iter();
            let own = names.find(|own| own.scope.is_none() && own.name.to_lowercase() == wanted)?;
            return Some(PivotSource::Table(own.name.clone()));
        }
        let name = cache.attribute(node, "sheet")?.to_lowercase();
        let sheet = |sheet: &&SheetPart| sheet.name.to_lowercase() == name;
        let sheet: SheetId = sheets.iter().find(sheet)?.id;
        let range = Range::parse(&cache.attribute(node, "ref")?)?;
        Some(PivotSource::Cells { sheet, range })
    };
    found().unwrap_or(PivotSource::Outside)
}

pub(crate) fn cache_fields(tree: &XmlTree, date_1904: bool) -> Vec<CacheField> {
    let Some(list) = tree.child(tree.root(), ns::SHEET, "cacheFields") else {
        return Vec::new();
    };
    let read = |node: NodeId| {
        let shared = tree.child(node, ns::SHEET, "sharedItems");
        let is_own = tree.child(node, ns::SHEET, "fieldGroup").is_none()
            && tree.attribute(node, "formula").is_none()
            && flag(tree, node, "databaseField") != Some(false);
        let items = shared.into_iter().flat_map(|shared| tree.elements(shared));
        if let Some(found) = field_group(tree, list, node, date_1904) {
            return found;
        }
        // У столбца, чьи группы стоят отдельными полями, есть только ссылка.
        let is_own = is_own || is_plain_base(tree, node);
        // Вычисляемое поле описано одной формулой. Вычисляемые значения поля
        // записаны иначе и не поддерживаются.
        let has_items = tree
            .child(tree.root(), ns::SHEET, "calculatedItems")
            .is_some();
        let formula = tree.attribute(node, "formula").filter(|_| {
            let group = tree.child(node, ns::SHEET, "fieldGroup");
            group.is_none() && !has_items
        });
        let formula = formula.map(|own| crate::text::decode(&own).into_owned());
        CacheField {
            name: crate::text::decode(&tree.attribute(node, "name").unwrap_or_default())
                .into_owned(),
            items: items.map(|item| value(tree, item, date_1904)).collect(),
            is_date: shared.is_some_and(|node| flag(tree, node, "containsDate") == Some(true)),
            lock: (!is_own && formula.is_none()).then_some(GROUPED),
            group: None,
            formula,
        }
    };
    tree.children_named(list, ns::SHEET, "cacheField")
        .map(read)
        .collect()
}

/// Только ссылка на поле с группами: сам столбец остался прежним.
fn is_plain_base(tree: &XmlTree, node: NodeId) -> bool {
    let group = tree.child(node, ns::SHEET, "fieldGroup");
    group.is_some_and(|group| tree.elements(group).next().is_none())
        && tree.attribute(node, "formula").is_none()
        && flag(tree, node, "databaseField") != Some(false)
}

/// Группа поля: часть даты, диапазоны чисел или ручной набор. Незнакомый вид
/// оставляет сводную прежней.
fn field_group(tree: &XmlTree, list: NodeId, node: NodeId, date_1904: bool) -> Option<CacheField> {
    let group = tree.child(node, ns::SHEET, "fieldGroup")?;
    if tree.attribute(node, "formula").is_some() {
        return None;
    }
    let base = number::<usize>(tree, group, "base")?;
    let base = tree
        .children_named(list, ns::SHEET, "cacheField")
        .nth(base)?;
    // Группы поверх других групп остаются как в файле.
    if flag(tree, base, "databaseField") == Some(false) {
        return None;
    }
    let name = |node: NodeId| -> String {
        let name = tree.attribute(node, "name").unwrap_or_default();
        crate::text::decode(&name).into_owned()
    };
    let shared = tree.child(base, ns::SHEET, "sharedItems");
    let items = tree.child(group, ns::SHEET, "groupItems")?;
    let items: Vec<NodeId> = tree.elements(items).collect();
    let by = match tree.child(group, ns::SHEET, "rangePr") {
        Some(range) => ranges(tree, range, shared, date_1904)?,
        None => {
            let places = tree.child(group, ns::SHEET, "discretePr")?;
            let places = tree.elements(places).map(|own| number(tree, own, "v"));
            let places: Vec<usize> = places.collect::<Option<_>>()?;
            let known: Vec<Value> = tree
                .elements(shared?)
                .map(|own| value(tree, own, date_1904))
                .collect();
            if places.len() != known.len() || places.iter().any(|at| *at >= items.len()) {
                return None;
            }
            GroupBy::Items {
                groups: items
                    .iter()
                    .map(|own| value(tree, *own, date_1904))
                    .collect(),
                places: known.into_iter().zip(places).collect(),
            }
        }
    };
    let group = PivotGroup {
        base: name(base),
        by,
    };
    let values = match &group.by {
        GroupBy::Items { groups, .. } => groups.clone(),
        GroupBy::Numbers(_) => group.domain(&[], date_1904),
        GroupBy::Date { part, .. } => {
            // Годы названы в самом файле, остальные части всегда одни и те же.
            let last = items.len().checked_sub(1)?;
            let values = items.iter().enumerate().map(|(at, item)| match at {
                0 => Some(Value::Blank),
                at if at == last => Some(Value::text(DatePart::LATE)),
                _ if *part == DatePart::Years => {
                    let text = tree.attribute(*item, "v")?;
                    text.trim().parse().ok().map(Value::Number)
                }
                at => Some(Value::Number((at - 1 + part.first()) as f64)),
            });
            values.collect::<Option<_>>()?
        }
    };
    (values.len() == items.len()).then(|| CacheField {
        name: name(node),
        items: values,
        is_date: false,
        lock: None,
        group: Some(group),
        formula: None,
    })
}

/// Границы и шаг из описания диапазонов. По умолчанию границы берутся по данным.
fn ranges(
    tree: &XmlTree,
    range: NodeId,
    shared: Option<NodeId>,
    date_1904: bool,
) -> Option<GroupBy> {
    let keeps = |name: &str| flag(tree, range, name) == Some(false);
    let (keeps_start, keeps_end) = (keeps("autoStart"), keeps("autoEnd"));
    let Some(part) = tree
        .attribute(range, "groupBy")
        .filter(|own| own != "range")
    else {
        let is_whole = shared.is_some_and(|own| {
            let has = |name: &str| flag(tree, own, name) == Some(true);
            has("containsInteger") && !has("containsNonInteger")
        });
        let step = number::<f64>(tree, range, "groupInterval").unwrap_or(1.0);
        return (step > 0.0).then_some(GroupBy::Numbers(NumberSteps {
            start: number(tree, range, "startNum")?,
            end: number(tree, range, "endNum")?,
            step,
            keeps_start,
            keeps_end,
            is_whole: is_whole && step.fract() == 0.0,
            is_date: false,
        }));
    };
    let part = DatePart::from_name(&part)?;
    let day = |name: &str| {
        let text = tree.attribute(range, name)?;
        let serial = super::cells::iso_date(text.trim())?;
        Some(if date_1904 {
            serial - OFFSET_1904
        } else {
            serial
        })
    };
    let step = number::<f64>(tree, range, "groupInterval").unwrap_or(1.0);
    if part == DatePart::Days && step > 1.0 {
        let end = day("endDate")?;
        return Some(GroupBy::Numbers(NumberSteps {
            start: day("startDate")?.floor(),
            // Без заданной границы в файле стоит день после последнего.
            end: if keeps_end { end } else { end.ceil() - 1.0 },
            step,
            keeps_start,
            keeps_end,
            is_whole: true,
            is_date: true,
        }));
    }
    let bounds = match keeps_start || keeps_end {
        true => Some((day("startDate")?, day("endDate")?)),
        false => None,
    };
    Some(GroupBy::Date { part, bounds })
}

pub(super) fn value(tree: &XmlTree, node: NodeId, date_1904: bool) -> Value {
    let raw = tree.attribute(node, "v").unwrap_or_default();
    let known = match tree.local_name(node) {
        "n" => raw.trim().parse().ok().map(Value::number),
        "s" => Some(Value::text(crate::text::decode(&raw))),
        "b" => Some(Value::Bool(matches!(raw.trim(), "1" | "true"))),
        "e" => Some(Value::Error(
            ro_calc::ErrorKind::parse(raw.trim()).unwrap_or(ro_calc::ErrorKind::Value),
        )),
        "d" => super::cells::iso_date(raw.trim()).map(|serial| {
            Value::Number(match date_1904 {
                true => serial - OFFSET_1904,
                false => serial,
            })
        }),
        _ => None,
    };
    known.unwrap_or(Value::Blank)
}

impl Reader<'_> {
    fn note(&mut self, reason: Phrase) {
        self.lock.get_or_insert(reason);
    }

    fn list(&self, name: &str) -> impl Iterator<Item = NodeId> {
        let list = self.tree.child(self.tree.root(), ns::SHEET, name);
        list.into_iter().flat_map(|list| self.tree.elements(list))
    }

    fn axis(&self, name: &str) -> Vec<i64> {
        self.list(name)
            .filter_map(|node| number(self.tree, node, "x"))
            .collect()
    }

    /// Поля фильтра и номер единственного выбранного значения.
    fn pages(&mut self) -> Vec<(usize, Option<usize>)> {
        let mut output = Vec::new();
        for node in self.list("pageFields").collect::<Vec<_>>() {
            let field = number::<usize>(self.tree, node, "fld");
            match field.filter(|field| *field < self.fields.len()) {
                Some(field) => output.push((field, number(self.tree, node, "item"))),
                None => self.note(SPECIAL),
            }
        }
        output
    }

    fn values(&mut self) -> Vec<PivotValue> {
        let tree = self.tree;
        let mut output = Vec::new();
        for node in self.list("dataFields").collect::<Vec<_>>() {
            let field = number::<usize>(tree, node, "fld").unwrap_or(usize::MAX);
            if field >= self.fields.len() {
                self.note(SPECIAL);
                continue;
            }
            let total = tree.attribute(node, "subtotal");
            let total = PivotTotal::from_name(total.as_deref().unwrap_or("sum"));
            let show = tree.attribute(node, "showDataAs");
            let show = PivotShow::from_name(show.as_deref().unwrap_or("normal"));
            // Новые вычисления Excel описывает в расширении.
            let extended = tree
                .descendants(node)
                .find_map(|node| tree.attribute(node, "pivotShowAs"));
            let show = match extended {
                Some(name) => PivotShow::from_name(&name).filter(|own| own.is_extended()),
                None => show.filter(|own| !own.is_extended()),
            };
            if total.is_none() || show.is_none() {
                self.note(SHOWN);
            }
            let show = show.unwrap_or_default();
            let code = number::<u32>(tree, node, "numFmtId").and_then(|id| self.codes.get(&id));
            let is_plain = |code: &&String| {
                *code == NumberFormat::GENERAL || show.is_percentage() && *code == "0.00%"
            };
            // Имя может отсутствовать, тогда Excel составляет его сам.
            let name = tree.attribute(node, "name").unwrap_or_else(|| {
                let field = &self.fields[field].name;
                let measure = field.strip_prefix("[Measures].[");
                if let Some(measure) = measure.and_then(|own| own.strip_suffix(']')) {
                    return measure.replace("]]", "]").into();
                }
                let title = total.unwrap_or_default().title().get(Language::English);
                format!("{title} of {field}").into()
            });
            output.push(PivotValue {
                field,
                total: total.unwrap_or_default(),
                show,
                base: None,
                name: crate::text::decode(&name).into_owned(),
                number: code
                    .filter(|code| !is_plain(code))
                    .map(|code| NumberFormat::new(code)),
            });
        }
        output
    }

    /// Базовые поля дополнительных вычислений. Значение поля названо номером в
    /// списке, который к этому времени уже прочитан.
    fn bases(&mut self, output: &mut PivotTable) {
        let tree = self.tree;
        let nodes: Vec<NodeId> = self.list("dataFields").collect();
        let is_known = |own: &&NodeId| {
            number::<usize>(tree, **own, "fld").is_some_and(|field| field < output.fields.len())
        };
        let nodes: Vec<NodeId> = nodes.iter().filter(is_known).copied().collect();
        let fields = &output.fields;
        for (value, node) in output.values.iter_mut().zip(nodes) {
            if !value.show.needs_base() {
                continue;
            }
            let field = number::<usize>(tree, node, "baseField").and_then(|at| fields.get(at));
            let item = match number::<usize>(tree, node, "baseItem") {
                _ if !value.show.needs_item() => Some(PivotNeighbour::Previous),
                Some(PREVIOUS) => Some(PivotNeighbour::Previous),
                Some(NEXT) => Some(PivotNeighbour::Next),
                at => {
                    let items = field.map_or(&[][..], |own| &own.items);
                    let item = at.and_then(|at| items.get(at));
                    item.map(|own| PivotNeighbour::Item(own.value.clone()))
                }
            };
            value.base = field.zip(item).map(|(field, item)| PivotBase {
                field: field.name.clone(),
                item,
            });
            if value.base.is_none() {
                self.lock.get_or_insert(SHOWN);
            }
        }
    }

    fn pivot_fields(&mut self, output: &mut PivotTable, pages: &[(usize, Option<usize>)]) {
        let tree = self.tree;
        let nodes: Vec<NodeId> = self.list("pivotFields").collect();
        let mut forms = Vec::new();
        for index in 0..self.fields.len() {
            let mut field = PivotField::new(&self.fields[index].name);
            field.is_date = self.fields[index].is_date;
            field.group.clone_from(&self.fields[index].group);
            field.formula.clone_from(&self.fields[index].formula);
            if let Some(reason) = self.fields[index].lock {
                self.note(reason);
            }
            let Some(node) = nodes.get(index).copied() else {
                output.fields.push(field);
                continue;
            };
            let is_on = |name: &str| flag(tree, node, name).unwrap_or(true);
            let is_line = output.rows.contains(&index) || output.columns.contains(&index);
            let page = pages.iter().find(|(own, _)| *own == index);
            let caption = tree.attribute(node, "name");
            field.caption = caption.map(|name| crate::text::decode(&name).into_owned());
            let own = SUBTOTALS
                .into_iter()
                .filter(|(_, name)| flag(tree, node, &format!("{name}Subtotal")) == Some(true));
            field.subtotals = own.map(|(total, _)| total).collect();
            field.subtotal_below = !is_on("subtotalTop");
            field.repeats_label = tree.descendants(node).any(|own| {
                tree.local_name(own) == "pivotField"
                    && flag(tree, own, "fillDownLabels") == Some(true)
            });
            field.has_subtotal = is_on("defaultSubtotal") || !field.subtotals.is_empty();
            field.order = self.order(node);
            let title = field.name.to_lowercase();
            let mut slicers = self.slicers.iter();
            let slicer = slicers.find(|own| own.field.to_lowercase() == title);
            let slicer = slicer.copied();
            field.is_sliced = slicer.is_some();
            if field.is_sliced && !is_line && page.is_none() {
                field.items = self.items(node, index, slicer);
            }
            if is_line || page.is_some() {
                let is_special = is_line && is_on("showAll")
                    || flag(tree, node, "insertBlankRow") == Some(true)
                    || flag(tree, node, "hiddenLevel") == Some(true);
                if is_special {
                    self.note(SPECIAL);
                }
                field.items = self.items(node, index, slicer);
            }
            if let Some((_, Some(only))) = page {
                for (at, item) in field.items.iter_mut().enumerate() {
                    item.is_hidden = at != *only;
                }
            }
            if output.rows.contains(&index) {
                let form = match (is_on("compact"), is_on("outline")) {
                    (true, true) => PivotForm::Compact,
                    (false, true) => PivotForm::Outline,
                    (_, false) => PivotForm::Tabular,
                };
                forms.push(form);
            }
            if field.group.is_some() && field.order == PivotOrder::Manual {
                // Excel не отмечает календарный порядок групп.
                let place = |item: &PivotItem| {
                    let known = self.fields[index].items.iter();
                    known.into_iter().position(|own| *own == item.value)
                };
                if field.items.iter().map(place).is_sorted() {
                    field.order = PivotOrder::Ascending;
                }
            }
            output.fields.push(field);
        }
        let root = tree.root();
        let is_compact = flag(tree, root, "compact").unwrap_or(true);
        let is_outline = flag(tree, root, "outline").unwrap_or(false);
        output.form = match forms.first() {
            Some(form) => *form,
            None if is_compact => PivotForm::Compact,
            None if is_outline => PivotForm::Outline,
            None => PivotForm::Tabular,
        };
        if forms.iter().any(|form| *form != output.form) {
            self.note(SPECIAL);
        }
    }

    fn order(&mut self, node: NodeId) -> PivotOrder {
        let tree = self.tree;
        let descending = match tree.attribute(node, "sortType").as_deref() {
            Some("ascending") => false,
            Some("descending") => true,
            _ => return PivotOrder::Manual,
        };
        let Some(scope) = tree.child(node, ns::SHEET, "autoSortScope") else {
            return match descending {
                true => PivotOrder::Descending,
                false => PivotOrder::Ascending,
            };
        };
        let named = |name: &str| -> Vec<NodeId> {
            let nodes = tree.descendants(scope);
            nodes
                .filter(|node| tree.local_name(*node) == name)
                .collect()
        };
        let (references, items) = (named("reference"), named("x"));
        if let ([reference], [item]) = (references.as_slice(), items.as_slice())
            && tree.attribute(*reference, "field").as_deref() == Some(VALUES_REFERENCE)
        {
            let value = number(tree, *item, "v").unwrap_or_default();
            return PivotOrder::ByValue { value, descending };
        }
        self.note(SPECIAL);
        PivotOrder::Manual
    }

    fn items(
        &mut self,
        node: NodeId,
        field: usize,
        slicer: Option<&SlicerCache>,
    ) -> Vec<PivotItem> {
        let tree = self.tree;
        let list = tree.child(node, ns::SHEET, "items");
        let mut output = Vec::new();
        for item in list.into_iter().flat_map(|list| tree.elements(list)) {
            match tree.attribute(item, "t").as_deref() {
                None | Some("data") => {}
                Some("default") => continue,
                Some(name) => {
                    if subtotal(name).is_none() {
                        self.note(SPECIAL);
                    }
                    continue;
                }
            }
            let place = number::<usize>(tree, item, "x");
            let value = place
                .and_then(|at| self.fields[field].items.get(at))
                .cloned();
            if value.is_none() {
                self.note(SPECIAL);
            }
            let caption = tree.attribute(item, "n");
            output.push(PivotItem {
                value: value.unwrap_or(Value::Blank),
                caption: caption.map(|name| crate::text::decode(&name).into_owned()),
                is_hidden: flag(tree, item, "h") == Some(true),
                is_collapsed: flag(tree, item, "sd") == Some(false),
                is_empty: place
                    .and_then(|at| slicer?.items.get(&at))
                    .is_some_and(|(_, is_empty)| *is_empty),
            });
        }
        // Поле вне осей может не перечислять значений, их знает сам срез.
        if output.is_empty()
            && let Some(slicer) = slicer
        {
            let known = self.fields[field].items.iter().enumerate();
            output.extend(known.map(|(at, value)| {
                let state = slicer.items.get(&at).copied();
                let (is_on, is_empty) = state.unwrap_or((true, false));
                PivotItem {
                    value: value.clone(),
                    caption: None,
                    is_hidden: !is_on,
                    is_collapsed: false,
                    is_empty,
                }
            }));
        }
        output
    }

    /// Строки или столбцы готовой области. `r` — сколько уровней взято у
    /// предыдущей. При `has_values` последний номер — само значение.
    fn lines(&mut self, name: &str, has_values: bool) -> Vec<PivotLine> {
        let tree = self.tree;

        let mut output: Vec<PivotLine> = Vec::new();
        let mut before: Vec<usize> = Vec::new();
        for node in self.list(name).collect::<Vec<_>>() {
            let kind = tree.attribute(node, "t");
            let total = kind.as_deref().and_then(subtotal);
            let kind = match kind.as_deref() {
                None | Some("data") => LineKind::Item,
                Some("default") => LineKind::Subtotal,
                Some("grand") => LineKind::Grand,
                Some(_) if total.is_some() => LineKind::Subtotal,
                Some(_) => {
                    self.note(SPECIAL);
                    LineKind::Subtotal
                }
            };
            let repeated = number::<usize>(tree, node, "r").unwrap_or(0);
            let mut path: Vec<usize> = before.iter().take(repeated).copied().collect();
            let own = tree.children_named(node, ns::SHEET, "x");
            path.extend(own.map(|x| number(tree, x, "v").unwrap_or(0)));
            before.clone_from(&path);
            match kind {
                LineKind::Grand => path.clear(),
                LineKind::Item if has_values => {
                    path.pop();
                }
                _ => {}
            }
            output.push(PivotLine {
                path,
                kind,
                value: number(tree, node, "i").unwrap_or(0),
                total,
                is_title: false,
            });
        }
        output
    }

    /// Совпадает ли готовая область с той, какую построило бы приложение.
    fn check(&mut self, output: &PivotTable, location: NodeId) {
        let tree = self.tree;
        let root = tree.root();
        let is_known = |lines: &[PivotLine], axis: &[usize]| {
            lines.iter().all(|line| {
                let mut path = line.path.iter().zip(axis);
                line.path.len() <= axis.len()
                    && path.all(|(item, field)| *item < output.fields[*field].items.len())
                    && line.value < output.values.len().max(1)
            })
        };
        let header = match (output.columns.len(), output.splits_columns()) {
            (0, true) => 1 + usize::from(output.shows_values_row()),
            (0, false) => {
                let is_single = output.values.len() == 1 && !output.rows.is_empty();
                1 + usize::from(output.is_classic && is_single)
            }
            (count, false) => count + 1,
            (count, true) => count + 2,
        };
        let has_labels = !(output.rows.is_empty() && output.columns.is_empty());
        let labels = match output.form {
            _ if !has_labels && !output.values.is_empty() && !output.splits_rows() => 0,
            PivotForm::Compact => 1,
            _ => (output.rows.len() + usize::from(output.splits_rows())).max(1),
        };
        let height = output.header_rows as usize + output.row_lines.len();
        let width = output.label_columns as usize + output.column_lines.len();
        let is_wrapped = number::<u32>(tree, location, "colPageCount").unwrap_or(1) > 1;
        let is_plain = is_known(&output.row_lines, &output.rows)
            && is_known(&output.column_lines, &output.columns)
            && header == output.header_rows as usize
            && labels == output.label_columns as usize
            && height.max(2) == output.range.rows() as usize
            && width == output.range.columns() as usize
            && !is_wrapped
            && output.fields.len() == self.list("pivotFields").count()
            && flag(tree, root, "showHeaders") != Some(false)
            // Образца с объединением в форме структуры нет.
            && !(output.merges_labels && output.form == PivotForm::Outline)
            && tree.child(root, ns::SHEET, "conditionalFormats").is_none();
        if !is_plain {
            self.note(SPECIAL);
        }
    }
}
