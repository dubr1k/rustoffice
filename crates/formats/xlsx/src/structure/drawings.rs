//! Рисунки, фигуры и диаграммы листа: место и ссылки на данные.

use ro_calc::SheetId;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::Package;
use ro_sheets::Corner;

use super::Patches;
use super::context::{Context, set_text};
use super::track::Track;
use crate::XlsxError;
use crate::read::SheetPart;
use crate::read::drawing::{SHEET_DRAWING, corner, placement};

pub(super) fn patches(
    context: &Context,
    source: &Package,
    sheet: &SheetPart,
) -> Result<Patches, XlsxError> {
    let mut output = Patches::new();
    let Some(part) = source.related(&sheet.part, "drawing")? else {
        return Ok(output);
    };
    if !source.contains(&part) {
        return Ok(output);
    }
    let tree = source.xml(&part)?;
    let mut patch = Patch::new();
    let track = context.track(sheet.id);
    if !track.is_still() {
        for node in tree.descendants(tree.root()) {
            if matches!(tree.local_name(node), "twoCellAnchor" | "oneCellAnchor") {
                anchor(&tree, node, &track, &mut patch);
            }
        }
    }
    links(context, sheet.id, &tree, &mut patch)?;
    output.push((part.clone(), patch));
    for relationship in source.relationships(&part)? {
        let is_chart = relationship.is_kind("chart") || relationship.is_kind("chartEx");
        if !is_chart || !source.contains(&relationship.target) {
            continue;
        }
        output.extend(chart(context, source, sheet.id, relationship.target)?);
    }
    Ok(output)
}

fn anchor(tree: &XmlTree, node: NodeId, track: &Track, patch: &mut Patch) {
    let Some(from) = corner(tree, node, "from") else {
        return;
    };
    let to = corner(tree, node, "to");
    let (start, end) = track.corners(placement(tree, node), from, to);
    let mut write = |name: &str, known: Corner, moved: Corner| {
        let Some(node) = tree.child(node, SHEET_DRAWING, name) else {
            return;
        };
        let mut set = |name: &str, text: &str| {
            if let Some(node) = tree.child(node, SHEET_DRAWING, name) {
                set_text(tree, node, text, patch);
            }
        };
        set("col", &moved.cell.column.to_string());
        set("row", &moved.cell.row.to_string());
        // Угол удалённой ячейки встаёт ровно на границу.
        if known.x != moved.x {
            set("colOff", "0");
        }
        if known.y != moved.y {
            set("rowOff", "0");
        }
    };
    write("from", from, start);
    if let (Some(to), Some(end)) = (to, end) {
        write("to", to, end);
    }
}

/// Надписи, текст которых берётся из ячейки, и снимки области.
fn links(
    context: &Context,
    sheet: SheetId,
    tree: &XmlTree,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    for node in tree.descendants(tree.root()) {
        for name in ["textlink", "cellRange"] {
            context.attribute(tree, node, name, Some(sheet), patch)?;
        }
    }
    Ok(())
}

fn chart(
    context: &Context,
    source: &Package,
    sheet: SheetId,
    part: String,
) -> Result<Patches, XlsxError> {
    let tree = source.xml(&part)?;
    let mut patch = Patch::new();
    for node in tree.descendants(tree.root()) {
        // Ряды, скрытые фильтром диаграммы, описаны элементами `sqref`.
        if matches!(tree.local_name(node), "f" | "nf" | "sqref") {
            context.text(&tree, node, Some(sheet), &mut patch)?;
        }
    }
    let mut output = Patches::new();
    if let Some(shapes) = source.related(&part, "chartUserShapes")?
        && source.contains(&shapes)
    {
        let mut patch = Patch::new();
        links(context, sheet, &source.xml(&shapes)?, &mut patch)?;
        output.push((shapes, patch));
    }
    output.push((part, patch));
    Ok(output)
}
