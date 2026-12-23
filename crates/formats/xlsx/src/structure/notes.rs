//! Примечания и обсуждения: адреса ячеек и рамки на листе.

use ro_calc::Cell;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, Relationship};

use super::Patches;
use super::context::{Context, set, set_text};
use super::track::Track;
use crate::XlsxError;
use crate::read::SheetPart;

pub(super) fn patches(
    context: &Context,
    source: &Package,
    sheet: &SheetPart,
) -> Result<Patches, XlsxError> {
    let track = context.track(sheet.id);
    let mut output = Patches::new();
    if track.is_still() {
        return Ok(output);
    }
    for relationship in source.relationships(&sheet.part)? {
        if relationship.is_external() || !source.contains(&relationship.target) {
            continue;
        }
        if !is_attached(&relationship) {
            continue;
        }
        let is_frame = relationship.is_kind("vmlDrawing");
        let tree = source.xml(&relationship.target)?;
        let patch = if is_frame {
            frames(&tree, &track)
        } else {
            notes(&tree, &track)
        };
        output.push((relationship.target, patch));
    }
    Ok(output)
}

/// Часть с адресами ячеек, к которым относятся примечания.
pub(super) fn is_attached(relationship: &Relationship) -> bool {
    let kinds = ["comments", "threadedComment", "vmlDrawing"];
    kinds.iter().any(|kind| relationship.is_kind(kind))
}

fn notes(tree: &XmlTree, track: &Track) -> Patch {
    let mut patch = Patch::new();
    for node in tree.descendants(tree.root()) {
        if !matches!(tree.local_name(node), "comment" | "threadedComment") {
            continue;
        }
        let cell = tree
            .attribute(node, "ref")
            .and_then(|text| Cell::parse(&text));
        let Some(cell) = cell else { continue };
        match track.cell(cell) {
            Some(moved) => set(tree, node, "ref", &moved.to_string(), &mut patch),
            None => patch.delete(tree.span(node)),
        }
    }
    patch
}

/// Рамки примечаний в прежнем формате VML. Рамка едет вслед за ячейкой.
fn frames(tree: &XmlTree, track: &Track) -> Patch {
    let mut patch = Patch::new();
    for shape in tree.elements(tree.root()) {
        let mut parts = tree.elements(shape);
        let data = parts.find(|node| tree.local_name(*node) == "ClientData");
        let Some(data) = data else { continue };
        let part = |name: &str| {
            let mut parts = tree.elements(data);
            parts.find(|node| tree.local_name(*node) == name)
        };
        let (Some(row), Some(column)) = (part("Row"), part("Column")) else {
            continue;
        };
        let index = |node: NodeId| tree.text(node).trim().parse::<u32>().unwrap_or(0);
        let cell = Cell::new(index(row), index(column));
        let Some(moved) = track.cell(cell) else {
            patch.delete(tree.span(shape));
            continue;
        };
        set_text(tree, row, &moved.row.to_string(), &mut patch);
        set_text(tree, column, &moved.column.to_string(), &mut patch);
        if let Some(anchor) = part("Anchor")
            && let Some(text) = follow(&tree.text(anchor), cell, moved)
        {
            set_text(tree, anchor, &text, &mut patch);
        }
    }
    patch
}

/// Восемь чисел: столбец и отступ, строка и отступ для двух углов.
fn follow(text: &str, from: Cell, to: Cell) -> Option<String> {
    if from == to {
        return None;
    }
    let numbers: Option<Vec<i64>> = text
        .split(',')
        .map(|part| part.trim().parse().ok())
        .collect();
    let mut numbers = numbers.filter(|numbers| numbers.len() == 8)?;
    let columns = i64::from(to.column) - i64::from(from.column);
    let rows = i64::from(to.row) - i64::from(from.row);
    for (index, by) in [(0, columns), (2, rows), (4, columns), (6, rows)] {
        numbers[index] = (numbers[index] + by).max(0);
    }
    let parts: Vec<String> = numbers.iter().map(i64::to_string).collect();
    Some(parts.join(", "))
}
