//! Рамки примечаний в прежнем формате VML. Без рамки Excel примечание не
//! показывает.

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};

use super::{Change, append, free_part};
use crate::XlsxError;
use crate::write::{UP_TO_DRAWING, after};

const RELATION: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/vmlDrawing";
const RELATIONS: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.vmlDrawing";

/// На столько номеров фигур рассчитан один рисунок VML.
const BLOCK: u32 = 1024;

pub(super) fn write(
    package: &mut Package,
    sheet: &str,
    tree: &XmlTree,
    changes: &[Change<'_>],
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let holder = tree.child(tree.root(), ns::SHEET, "legacyDrawing");
    let id = holder.and_then(|node| tree.attribute_ns(node, ns::REL, "id"));
    let known = match id {
        Some(id) => {
            let mut all = package.relationships(sheet)?.into_iter();
            all.find(|known| known.id == id).map(|known| known.target)
        }
        None => None,
    };
    let known = known.filter(|part| package.contains(part));
    let is_adding = changes
        .iter()
        .any(|change| matches!(change, Change::Add(_)));
    let part = match known {
        Some(part) => part,
        None if !is_adding => return Ok(()),
        None => {
            let part = free_part(package, "xl/drawings/vmlDrawing", "vml");
            let drawings = package.part_names().filter(|name| name.ends_with(".vml"));
            let block = drawings.count() as u32 + 1;
            package.add_part(&part, TYPE, blank(block).into_bytes())?;
            let id = package.add_relationship(sheet, RELATION, &part)?;
            let p = tree.prefix(tree.root());
            let xml = format!("<{p}legacyDrawing xmlns:r=\"{RELATIONS}\" r:id=\"{id}\"/>");
            match holder {
                Some(node) => patch.replace(tree.span(node), xml),
                None => {
                    // Ссылка на рисунки стоит сразу перед ссылкой на рамки.
                    let drawing = tree.child(tree.root(), ns::SHEET, "drawing");
                    let place = drawing.map(|node| tree.span(node).end);
                    patch.insert(place.unwrap_or_else(|| after(tree, UP_TO_DRAWING)), xml);
                }
            }
            part
        }
    };
    let frames = package.xml(&part)?;
    let mut own = Patch::new();
    let shapes: Vec<(NodeId, Option<Cell>)> = frames
        .elements(frames.root())
        .filter(|node| frames.local_name(*node) == "shape")
        .map(|node| (node, place(&frames, node)))
        .collect();
    let mut left = shapes.len();
    let mut next = next_number(&frames);
    let mut added = String::new();
    for change in changes {
        match change {
            Change::Remove(old) => {
                for (node, _) in shapes.iter().filter(|(_, cell)| *cell == Some(old.cell)) {
                    own.delete(frames.span(*node));
                    left -= 1;
                }
            }
            Change::Add(new) => {
                added.push_str(&frame(new.cell, next));
                next += 1;
                left += 1;
            }
            Change::Rewrite(_) => {}
        }
    }
    if left == 0 {
        if let Some(node) = holder {
            patch.delete(tree.span(node));
        }
        package.remove_part(sheet, &part)?;
        return Ok(());
    }
    append(&frames, frames.root(), &added, &mut own);
    package.patch(&part, own)?;
    Ok(())
}

/// Ячейка, к которой относится рамка.
fn place(tree: &XmlTree, shape: NodeId) -> Option<Cell> {
    let mut parts = tree.elements(shape);
    let data = parts.find(|node| tree.local_name(*node) == "ClientData")?;
    let number = |name: &str| {
        let mut parts = tree.elements(data);
        let node = parts.find(|node| tree.local_name(*node) == name)?;
        tree.text(node).trim().parse::<u32>().ok()
    };
    Some(Cell::new(number("Row")?, number("Column")?))
}

fn next_number(tree: &XmlTree) -> u32 {
    let number = |node| {
        let id = tree.attribute(node, "id")?;
        id.strip_prefix("_x0000_s")?.parse::<u32>().ok()
    };
    let shapes = tree.elements(tree.root());
    if let Some(last) = shapes.filter_map(number).max() {
        return last.saturating_add(1);
    }
    let mut all = tree.descendants(tree.root());
    let map = all.find(|node| tree.local_name(*node) == "idmap");
    let block = map.and_then(|node| tree.attribute(node, "data"));
    let block = block.and_then(|text| text.split(',').next()?.trim().parse::<u32>().ok());
    block.unwrap_or(1).saturating_mul(BLOCK).saturating_add(1)
}

fn blank(block: u32) -> String {
    format!(
        "<xml xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\">\
         <o:shapelayout v:ext=\"edit\"><o:idmap v:ext=\"edit\" data=\"{block}\"/></o:shapelayout>\
         <v:shapetype id=\"_x0000_t202\" coordsize=\"21600,21600\" o:spt=\"202\" path=\"m,l,21600r21600,l21600,xe\"><v:stroke joinstyle=\"miter\"/><v:path gradientshapeok=\"t\" o:connecttype=\"rect\"/></v:shapetype></xml>"
    )
}

/// Скрытая рамка справа от ячейки, у края листа — слева. Пространства имён
/// объявлены в ней самой: чужая часть могла назвать их иначе.
fn frame(cell: Cell, number: u32) -> String {
    let left = match cell.column + 4 < MAX_COLUMNS {
        true => cell.column + 1,
        false => cell.column.saturating_sub(3),
    };
    let top = cell.row.saturating_sub(1).min(MAX_ROWS - 5);
    let (right, bottom) = (left + 2, top + 4);
    format!(
        "<v:shape xmlns:v=\"urn:schemas-microsoft-com:vml\" xmlns:o=\"urn:schemas-microsoft-com:office:office\" xmlns:x=\"urn:schemas-microsoft-com:office:excel\" \
         id=\"_x0000_s{number}\" type=\"#_x0000_t202\" style=\"position:absolute;width:108pt;height:59.25pt;z-index:1;visibility:hidden\" fillcolor=\"#ffffe1\" o:insetmode=\"auto\">\
         <v:fill color2=\"#ffffe1\"/><v:shadow on=\"t\" color=\"black\" obscured=\"t\"/><v:path o:connecttype=\"none\"/>\
         <v:textbox style=\"mso-direction-alt:auto\"><div style=\"text-align:left\"></div></v:textbox>\
         <x:ClientData ObjectType=\"Note\"><x:MoveWithCells/><x:SizeWithCells/><x:Anchor>{left}, 15, {top}, 2, {right}, 15, {bottom}, 4</x:Anchor>\
         <x:AutoFill>False</x:AutoFill><x:Row>{}</x:Row><x:Column>{}</x:Column></x:ClientData></v:shape>",
        cell.row, cell.column
    )
}
