//! Диаграммы листа: новые, изменённые и сохранённые точки остальных.

use std::collections::{BTreeSet, HashSet};

use ro_calc::{Cell, CellKey, SheetId, Value};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_drawing::Palette;
use ro_drawing::chart::{create, link_pivot, pivot_source, references, replace_points, update};
use ro_opc::{Package, ns};
use ro_sheets::charts::{Chart, ChartKind, DataRange, Series};
use ro_sheets::{ChartObject, SourcePoint, StructureChange, Workbook};

use super::drawing::{RELATIONS, place, replace_place};
use super::parts::free_part;
use crate::read::drawing::SHEET_DRAWING;
use crate::{XlsxError, XlsxFile};

const CHART: &str = "application/vnd.openxmlformats-officedocument.drawingml.chart+xml";

/// Диаграмма без точек, взятых из ячеек: их обновляет пересчёт.
fn bare(chart: &Chart) -> Chart {
    let mut chart = chart.clone();
    for own in &mut chart.series {
        fn clear<T>(data: &mut DataRange<T>) {
            if data.formula.is_some() {
                data.points.clear();
            }
        }
        clear(&mut own.name);
        clear(&mut own.categories);
        clear(&mut own.positions);
        clear(&mut own.values);
        clear(&mut own.sizes);
    }
    chart
}

/// Совпадает ли записанная диаграмма с задуманной.
pub(super) fn looks_same(a: &ChartObject, b: &ChartObject) -> bool {
    let plain = |chart: &Chart| {
        let mut chart = bare(chart);
        chart.accents.clear();
        // У круговой диаграммы осей нет, и записать их некуда.
        if chart.kind == ChartKind::Pie {
            chart.across = Default::default();
            chart.up = Default::default();
            chart.second = Default::default();
        }
        for own in &mut chart.series {
            (own.origin, own.accent) = (None, None);
            // Линия и маркеры есть не у всякого ряда, остальным файл их не
            // хранит.
            if !own.overlay.unwrap_or(chart.kind).is_traced() {
                own.trace = Default::default();
            }
        }
        chart
    };
    let is_linked = |own: &ChartObject| own.pivot.is_some();
    (&a.name, a.anchor, a.placement) == (&b.name, b.anchor, b.placement)
        && is_linked(a) == is_linked(b)
        && plain(&a.chart) == plain(&b.chart)
}

pub(super) fn is_same(a: &[ChartObject], b: &[ChartObject]) -> bool {
    let is_pair = |(a, b): (&ChartObject, &ChartObject)| {
        (a.place, &a.name, a.anchor, a.placement) == (b.place, &b.name, b.anchor, b.placement)
            && (a.chart == b.chart || bare(&a.chart) == bare(&b.chart))
    };
    a.len() == b.len() && a.iter().zip(b).all(is_pair)
}

/// Отношение, по которому привязка находит диаграмму.
fn relation(tree: &XmlTree, node: NodeId) -> Option<String> {
    let mut charts = tree.descendants_named(node, ns::CHART, "chart");
    let id = charts.find_map(|chart| tree.attribute_ns(chart, ns::REL, "id"))?;
    Some(id.into_owned())
}

/// Меняет и убирает прежние диаграммы. Возвращает отношения убранных.
pub(super) fn change(
    package: &mut Package,
    (drawing, nodes): (&XmlTree, &[NodeId]),
    [known, wanted]: [&[ChartObject]; 2],
    palette: &Palette,
    patch: &mut Patch,
) -> Result<Vec<String>, XlsxError> {
    let mut gone = Vec::new();
    for old in known {
        let Some(node) = old.place.and_then(|at| nodes.get(at)).copied() else {
            continue;
        };
        let Some(new) = wanted.iter().find(|new| new.place == old.place) else {
            patch.delete(drawing.span(node));
            gone.extend(relation(drawing, node));
            continue;
        };
        if old.name != new.name {
            let mut inside = drawing.descendants(node);
            if let Some(own) = inside.find(|node| drawing.local_name(*node) == "cNvPr") {
                patch.set_attribute(drawing, own, "name", Some(&new.name));
            }
        }
        if old.anchor != new.anchor {
            replace_place(drawing, node, &new.anchor, new.placement, patch);
        }
        // Часть берётся из самого файла: у копии листа она своя.
        if let Some(part) = &old.origin
            && bare(&old.chart) != bare(&new.chart)
        {
            let mut chart = colored(&new.chart, palette);
            for own in &mut chart.series {
                let same = old.chart.series.iter().find(|old| old.origin == own.origin);
                if let Some(old) = same.filter(|_| own.origin.is_some()) {
                    keep_points(own, old);
                }
            }
            let limits = *package.limits();
            let bytes = update(package.part(part)?, palette, &chart, &limits);
            let bytes = bytes.map_err(XlsxError::Unsupported)?;
            package.replace(part, bytes)?;
        }
    }
    Ok(gone)
}

/// Цвет темы записывается ссылкой на неё. В книге без темы ссылаться не на
/// что, там остаются сами цвета.
fn colored(chart: &Chart, palette: &Palette) -> Chart {
    let mut chart = chart.clone();
    if palette.accents().is_empty() {
        chart.accents.clear();
    }
    chart
}

/// Точки прежних ссылок остаются как в файле: изменившиеся запишет `write`.
fn keep_points(own: &mut Series, old: &Series) {
    fn keep<T: Clone>(own: &mut DataRange<T>, old: &DataRange<T>) {
        if own.formula.is_some() && own.formula == old.formula {
            own.points.clone_from(&old.points);
        }
    }
    keep(&mut own.name, &old.name);
    keep(&mut own.categories, &old.categories);
    keep(&mut own.positions, &old.positions);
    keep(&mut own.values, &old.values);
    keep(&mut own.sizes, &old.sizes);
}

/// Новая диаграмма: её часть и привязка с номером `id`.
pub(super) fn add(
    package: &mut Package,
    drawing: &str,
    (new, palette): (&ChartObject, &Palette),
    pivot: Option<&str>,
    id: u32,
) -> Result<String, XlsxError> {
    let part = free_part(package, "xl/charts/chart", "xml");
    let bytes = create(&colored(&new.chart, palette), None, None).into_bytes();
    let linked = link_pivot(&bytes, pivot, package.limits()).map_err(XlsxError::Unsupported)?;
    package.add_part(&part, CHART, linked.unwrap_or(bytes))?;
    let relation = package.add_relationship(drawing, &format!("{RELATIONS}/chart"), &part)?;
    let (name, kind, place) = place("xdr:", &new.anchor, new.placement);
    let (title, chart) = (escape_attribute(&new.name), ns::CHART);
    Ok(format!(
        "<xdr:{name} xmlns:xdr=\"{SHEET_DRAWING}\" xmlns:a=\"{}\"{kind}>{place}<xdr:graphicFrame macro=\"\">\
         <xdr:nvGraphicFramePr><xdr:cNvPr id=\"{id}\" name=\"{title}\"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
         <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>\
         <a:graphic><a:graphicData uri=\"{chart}\"><c:chart xmlns:c=\"{chart}\" xmlns:r=\"{RELATIONS}\" r:id=\"{relation}\"/></a:graphicData></a:graphic>\
         </xdr:graphicFrame><xdr:clientData/></xdr:{name}>",
        ns::DRAWING
    ))
}

pub(super) fn write(
    file: &XlsxFile,
    workbook: &Workbook,
    changed: &HashSet<CellKey>,
    package: &mut Package,
) -> Result<(), XlsxError> {
    link(file, workbook, package)?;
    if changed.is_empty() {
        return Ok(());
    }
    for layout in &workbook.layouts {
        let home = CellKey::new(layout.id, Cell::default());
        let is_copy = workbook.structure().iter().any(
            |change| matches!(change, StructureChange::Copy { sheet, .. } if *sheet == layout.id),
        );
        let parts: BTreeSet<String> = if is_copy {
            copied(file, layout.id)?
        } else {
            let origins = layout.charts.iter().filter_map(|c| c.origin.as_deref());
            origins.map(str::to_owned).collect()
        };
        for part in &parts {
            // Часть могла измениться, а диаграмма — исчезнуть с листа.
            if !package.contains(part) {
                continue;
            }
            let tree = package.xml(part)?;
            let mut patch = Patch::new();
            let pivot = pivot_source(&tree).and_then(|text| workbook.pivot_by_source(&text));
            for reference in references(&tree) {
                let points = workbook.chart_points(pivot, &reference.formula, home);
                let Some(cells) = points else {
                    continue;
                };
                if !cells.iter().any(|point| changed.contains(&point.key)) {
                    continue;
                }
                let points: Vec<Option<String>> = cells
                    .iter()
                    .map(|own| point(workbook, own, reference.numeric))
                    .collect();
                if points != reference.points {
                    replace_points(&tree, &reference, &points, &mut patch);
                }
            }
            package.patch(part, patch)?;
        }
    }
    Ok(())
}

/// Имя листа или сводной могло измениться, а сама диаграмма — остаться прежней.
fn link(file: &XlsxFile, workbook: &Workbook, package: &mut Package) -> Result<(), XlsxError> {
    for sheet in &file.sheets {
        let Some(layout) = workbook.layout(sheet.id) else {
            continue;
        };
        for old in &sheet.charts {
            let new = layout.charts.iter().find(|new| new.place == old.place);
            let (Some(new), Some(part)) = (new, old.origin.as_deref()) else {
                continue;
            };
            // Связь с нечитаемой сводной остаётся как в файле.
            if !package.contains(part) || new.pivot.is_none() && old.pivot.is_none() {
                continue;
            }
            let pivot = new.pivot.and_then(|id| workbook.pivot_source_name(id));
            let limits = *package.limits();
            let bytes = link_pivot(package.part(part)?, pivot.as_deref(), &limits);
            if let Some(bytes) = bytes.map_err(XlsxError::Unsupported)? {
                package.replace(part, bytes)?;
            }
        }
    }
    Ok(())
}

/// Диаграммы скопированного листа. Модель помнит части исходного.
fn copied(file: &XlsxFile, sheet: SheetId) -> Result<BTreeSet<String>, XlsxError> {
    let known = file.sheets.iter().find(|known| known.id == sheet);
    let Some(drawing) = known
        .map(|known| file.package.related(&known.part, "drawing"))
        .transpose()?
        .flatten()
    else {
        return Ok(BTreeSet::new());
    };
    let relationships = file.package.relationships(&drawing)?.into_iter();
    Ok(relationships
        .filter(|known| known.is_kind("chart") && file.package.contains(&known.target))
        .map(|known| known.target)
        .collect())
}

fn point(workbook: &Workbook, own: &SourcePoint, numeric: bool) -> Option<String> {
    let key = own.key;
    if let Some(label) = own.label.clone().filter(|_| !numeric) {
        return Some(label);
    }
    match workbook.book.value(key) {
        Value::Blank => None,
        Value::Number(number) if numeric => Some(number.to_string()),
        Value::Error(kind) if numeric => Some(kind.code().to_owned()),
        // Текст среди чисел Excel рисует нулём.
        _ if numeric => Some("0".into()),
        _ => Some(workbook.source_label(key)),
    }
}
