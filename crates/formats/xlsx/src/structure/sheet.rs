//! Описание листа вокруг ячеек: ссылки, объединения, фильтр и разрывы.

use ro_calc::{Range, SheetId};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::book::sources;
use super::context::{Context, moved, set};
use super::rules::RuleWriter;
use super::track::Track;
use super::{layout, links, rows};
use crate::XlsxError;
use crate::read::{flag, number};

pub(super) fn patch(context: &Context, sheet: SheetId, tree: &XmlTree) -> Result<Patch, XlsxError> {
    let track = context.track(sheet);
    let rules = RuleWriter {
        context,
        sheet,
        tree,
    };
    let mut patch = Patch::new();
    for node in tree.elements(tree.root()) {
        match tree.local_name(node) {
            "conditionalFormatting"
            | "dataValidations"
            | "protectedRanges"
            | "ignoredErrors"
            | "extLst" => {
                if rules.write(node, &mut patch)? {
                    patch.delete(tree.span(node));
                }
            }
            "hyperlinks" => links::write(context, sheet, tree, node, &track, &mut patch)?,
            "mergeCells" | "cellWatches" => list(tree, node, &track, &mut patch)?,
            "dataConsolidate" => sources(context, tree, node, &mut patch)?,
            _ if track.is_still() => {}
            "dimension" => {
                let text = tree.attribute(node, "ref").unwrap_or_default();
                let area = moved(&text, &track)?.unwrap_or_else(|| "A1".into());
                set(tree, node, "ref", &area, &mut patch);
            }
            "sheetViews" => layout::views(tree, node, &track, &mut patch),
            "cols" => layout::columns(tree, node, &track, &mut patch),
            "sheetData" => rows::write(tree, node, &track, &mut patch),
            "scenarios" => scenarios(tree, node, &track, &mut patch)?,
            "autoFilter" => filter(tree, node, &track, &mut patch)?,
            "sortState" => sort(tree, node, &track, &mut patch)?,
            "rowBreaks" => breaks(tree, node, |row| track.row(row), &mut patch),
            "colBreaks" => breaks(tree, node, |column| track.column(column), &mut patch),
            _ => {}
        }
    }
    Ok(patch)
}

/// Гиперссылки после одной сортировки.
pub(super) fn carry(context: &Context, sheet: SheetId, tree: &XmlTree) -> Result<Patch, XlsxError> {
    let track = context.track(sheet);
    let mut patch = Patch::new();
    if let Some(node) = tree.child(tree.root(), ns::SHEET, "hyperlinks") {
        links::write(context, sheet, tree, node, &track, &mut patch)?;
    }
    Ok(patch)
}

/// Перечень с областью у каждого элемента. Пустой перечень схема запрещает.
fn list(tree: &XmlTree, parent: NodeId, track: &Track, patch: &mut Patch) -> Result<(), XlsxError> {
    let is_merge = tree.local_name(parent) == "mergeCells";
    let mut own = Patch::new();
    let (mut total, mut left) = (0, 0);
    for node in tree.elements(parent) {
        let name = if tree.attribute(node, "ref").is_some() {
            "ref"
        } else {
            "r"
        };
        total += 1;
        let text = tree.attribute(node, name).unwrap_or_default();
        let area = moved(&text, track)?;
        // Объединение из одной ячейки ничего не объединяет.
        let area = area
            .filter(|text| !is_merge || Range::parse(text).is_some_and(|range| !range.is_single()));
        match area {
            Some(area) => {
                left += 1;
                set(tree, node, name, &area, &mut own);
            }
            None => own.delete(tree.span(node)),
        }
    }
    if total > 0 && left == 0 {
        patch.delete(tree.span(parent));
        return Ok(());
    }
    if left < total && tree.attribute(parent, "count").is_some() {
        set(tree, parent, "count", &left.to_string(), &mut own);
    }
    patch.append(own);
    Ok(())
}

/// Ячейки сценариев. Сценарий без ячеек Excel не принимает.
fn scenarios(
    tree: &XmlTree,
    list: NodeId,
    track: &Track,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let mut own = Patch::new();
    let (mut total, mut left) = (0, 0);
    for scenario in tree.children_named(list, ns::SHEET, "scenario") {
        total += 1;
        let mut inner = Patch::new();
        let mut count = 0;
        for cell in tree.children_named(scenario, ns::SHEET, "inputCells") {
            let text = tree.attribute(cell, "r").unwrap_or_default();
            match moved(&text, track)? {
                Some(place) => {
                    count += 1;
                    set(tree, cell, "r", &place, &mut inner);
                }
                None => inner.delete(tree.span(cell)),
            }
        }
        if count == 0 {
            own.delete(tree.span(scenario));
            continue;
        }
        left += 1;
        if tree.attribute(scenario, "count").is_some() {
            set(tree, scenario, "count", &count.to_string(), &mut inner);
        }
        own.append(inner);
    }
    if left == 0 {
        patch.delete(tree.span(list));
        return Ok(());
    }
    if let Some(results) = tree.attribute(list, "sqref") {
        let area = moved(&results, track)?;
        own.set_attribute(tree, list, "sqref", area.as_deref());
    }
    if left < total {
        // Номера показанного и текущего сценария могли стать чужими.
        for name in ["current", "show"] {
            if tree.attribute(list, name).is_some() {
                set(tree, list, name, "0", &mut own);
            }
        }
    }
    patch.append(own);
    Ok(())
}

/// Фильтр: область и номера столбцов внутри неё.
pub(super) fn filter(
    tree: &XmlTree,
    node: NodeId,
    track: &Track,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let text = tree.attribute(node, "ref").unwrap_or_default();
    let known = Range::parse(&text);
    let area = moved(&text, track)?.and_then(|text| Range::parse(&text));
    let (Some(known), Some(area)) = (known, area) else {
        patch.delete(tree.span(node));
        return Ok(());
    };
    set(tree, node, "ref", &area.to_string(), patch);
    for child in tree.elements(node) {
        match tree.local_name(child) {
            "filterColumn" => {
                let index = number::<u32>(tree, child, "colId").unwrap_or(0);
                let column = track.column(known.start.column.saturating_add(index));
                match column.and_then(|column| column.checked_sub(area.start.column)) {
                    Some(index) => set(tree, child, "colId", &index.to_string(), patch),
                    None => patch.delete(tree.span(child)),
                }
            }
            "sortState" => sort(tree, child, track, patch)?,
            _ => {}
        }
    }
    Ok(())
}

/// Сортировка. Без одного из своих столбцов она больше ничего не описывает.
pub(super) fn sort(
    tree: &XmlTree,
    node: NodeId,
    track: &Track,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let mut own = Patch::new();
    let conditions = tree.children_named(node, ns::SHEET, "sortCondition");
    for part in std::iter::once(node).chain(conditions) {
        let text = tree.attribute(part, "ref").unwrap_or_default();
        let Some(area) = moved(&text, track)? else {
            patch.delete(tree.span(node));
            return Ok(());
        };
        set(tree, part, "ref", &area, &mut own);
    }
    patch.append(own);
    Ok(())
}

fn breaks(tree: &XmlTree, list: NodeId, moved: impl Fn(u32) -> Option<u32>, patch: &mut Patch) {
    let mut own = Patch::new();
    let (mut count, mut manual) = (0, 0);
    for node in tree.children_named(list, ns::SHEET, "brk") {
        let index = number::<u32>(tree, node, "id").unwrap_or(0);
        match moved(index).filter(|index| *index > 0) {
            Some(index) => {
                set(tree, node, "id", &index.to_string(), &mut own);
                count += 1;
                manual += u32::from(flag(tree, node, "man") == Some(true));
            }
            None => own.delete(tree.span(node)),
        }
    }
    if count == 0 {
        patch.delete(tree.span(list));
        return;
    }
    for (name, value) in [("count", count), ("manualBreakCount", manual)] {
        if tree.attribute(list, name).is_some() {
            set(tree, list, name, &value.to_string(), &mut own);
        }
    }
    patch.append(own);
}
