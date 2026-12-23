//! Запись объектов изменившегося листа: рисунков, фигур и диаграмм.
//! Нетронутые объекты остаются своей исходной записью.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::Palette;
use ro_opc::{Package, ns};
use ro_sheets::{
    ChartAnchor, ChartObject, Corner, Placement, SheetFigure, SheetLayout, SheetPicture, Slicer,
    Workbook,
};

use super::parts::{HEAD, append, free_part};
use super::{UP_TO_DRAWING, after, charts, figures, pictures, slicers};
use crate::XlsxError;
use crate::read::drawing::{EMU, SHEET_DRAWING};

pub(super) const RELATIONS: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.drawing+xml";

/// Объекты листа до правки и после неё.
pub(super) struct Objects<'a> {
    pub pictures: [&'a [SheetPicture]; 2],
    pub charts: [&'a [ChartObject]; 2],
    pub figures: [&'a [SheetFigure]; 2],
    pub slicers: [&'a [Slicer]; 2],
    pub layout: &'a SheetLayout,
    pub workbook: &'a Workbook,
}

impl Objects<'_> {
    pub fn is_same(&self) -> bool {
        pictures::is_same(self.pictures[1], self.pictures[0])
            && charts::is_same(self.charts[1], self.charts[0])
            && figures::is_same(self.figures[1], self.figures[0])
            && slicers::is_same(self.slicers[1], self.slicers[0])
    }
}

/// `patch` — правка самого листа: в нём стоит ссылка на рисунок.
pub(super) fn write(
    package: &mut Package,
    (sheet, tree): (&str, &XmlTree),
    objects: &Objects,
    palette: &Palette,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let before = package.reachable()?;
    let part = package.related(sheet, "drawing")?;
    let part = match part.filter(|part| package.contains(part)) {
        Some(part) => part,
        None => create(package, sheet, tree, patch)?,
    };
    let drawing = package.xml(&part)?;
    let root = drawing.root();
    let nodes: Vec<NodeId> = drawing.elements(root).collect();
    let mut own = Patch::new();
    let [known, wanted] = objects.pictures;
    let mut gone = pictures::change(&drawing, &nodes, known, wanted, &mut own);
    let [known, wanted] = objects.figures;
    gone.extend(figures::change(
        (package, &part),
        (&drawing, &nodes),
        [known, wanted],
        &mut own,
    )?);
    slicers::change((&drawing, &nodes), objects.slicers, &mut own);
    let [known, wanted] = objects.charts;
    gone.extend(charts::change(
        package,
        (&drawing, &nodes),
        [known, wanted],
        palette,
        &mut own,
    )?);
    let mut id = drawing
        .descendants(root)
        .filter(|node| drawing.local_name(*node) == "cNvPr")
        .filter_map(|node| drawing.attribute(node, "id")?.parse::<u32>().ok())
        .max()
        .unwrap_or(1);
    let mut added = String::new();
    for new in wanted.iter().filter(|new| new.place.is_none()) {
        id = id.saturating_add(1);
        let pivot = new.pivot;
        let pivot = pivot.and_then(|id| objects.workbook.pivot_source_name(id));
        added.push_str(&charts::add(
            package,
            &part,
            (new, palette),
            pivot.as_deref(),
            id,
        )?);
    }
    let fresh = objects.pictures[1]
        .iter()
        .filter(|new| new.origin.is_none());
    for new in fresh {
        id = id.saturating_add(1);
        added.push_str(&pictures::add(package, &part, new, id)?);
    }
    let fresh = objects.figures[1].iter().filter(|new| new.origin.is_none());
    for new in fresh {
        let own = (new, objects.layout);
        added.extend(figures::add((package, &part), own, &mut id)?);
    }
    let fresh = objects.slicers[1].iter().filter(|new| new.origin.is_none());
    for new in fresh {
        id = id.saturating_add(1);
        added.push_str(&slicers::add(new, id));
    }
    append(&drawing, root, &added, &mut own);
    package.patch(&part, own)?;
    forget(package, &part, gone)?;
    package.sweep(&before)?;
    Ok(())
}

/// Удалённые изображение и диаграмма в файле не остаются, если их не
/// показывает другой объект.
fn forget(package: &mut Package, part: &str, mut gone: Vec<String>) -> Result<(), XlsxError> {
    let drawing = package.xml(part)?;
    let uses = |id: &str| {
        let mut all = drawing.descendants(drawing.root());
        all.any(|node| {
            let attributes = drawing.attributes(node);
            attributes.iter().any(|known| known.value == id)
        })
    };
    gone.sort();
    gone.dedup();
    for id in gone.iter().filter(|id| !uses(id)) {
        package.remove_relationship(part, id)?;
    }
    Ok(())
}

fn create(
    package: &mut Package,
    sheet: &str,
    tree: &XmlTree,
    patch: &mut Patch,
) -> Result<String, XlsxError> {
    let part = free_part(package, "xl/drawings/drawing", "xml");
    let body = format!(
        "{HEAD}<xdr:wsDr xmlns:xdr=\"{SHEET_DRAWING}\" xmlns:a=\"{}\"></xdr:wsDr>",
        ns::DRAWING
    );
    package.add_part(&part, TYPE, body.into_bytes())?;
    let id = package.add_relationship(sheet, &format!("{RELATIONS}/drawing"), &part)?;
    let p = tree.prefix(tree.root());
    let xml = format!("<{p}drawing xmlns:r=\"{RELATIONS}\" r:id=\"{id}\"/>");
    match tree.child(tree.root(), ns::SHEET, "drawing") {
        Some(node) => patch.replace(tree.span(node), xml),
        None => patch.insert(after(tree, UP_TO_DRAWING), xml),
    }
    Ok(part)
}

pub(super) fn emu(points: f64) -> i64 {
    (points * EMU).round() as i64
}

fn corner(p: &str, name: &str, at: &Corner) -> String {
    format!(
        "<{p}{name}><{p}col>{}</{p}col><{p}colOff>{}</{p}colOff><{p}row>{}</{p}row><{p}rowOff>{}</{p}rowOff></{p}{name}>",
        at.cell.column,
        emu(at.x),
        at.cell.row,
        emu(at.y)
    )
}

/// Имя привязки, её свойство и место.
pub(super) fn place(
    p: &str,
    anchor: &ChartAnchor,
    placement: Placement,
) -> (&'static str, &'static str, String) {
    match anchor {
        ChartAnchor::Cells { from, to } => {
            let place = corner(p, "from", from) + &corner(p, "to", to);
            let kind = match placement {
                Placement::MoveAndSize => " editAs=\"twoCell\"",
                Placement::Move => " editAs=\"oneCell\"",
                Placement::Fixed => " editAs=\"absolute\"",
            };
            ("twoCellAnchor", kind, place)
        }
        ChartAnchor::Sized {
            from,
            width,
            height,
        } => {
            let size = format!("<{p}ext cx=\"{}\" cy=\"{}\"/>", emu(*width), emu(*height));
            ("oneCellAnchor", "", corner(p, "from", from) + &size)
        }
    }
}

/// Переписывает привязку на новое место. Содержимое остаётся.
pub(super) fn replace_place(
    tree: &XmlTree,
    node: NodeId,
    anchor: &ChartAnchor,
    placement: Placement,
    patch: &mut Patch,
) {
    let p = tree.prefix(node);
    let (name, kind, place) = place(p, anchor, placement);
    let mut attributes = tree.source()[tree.open_tag(node)].to_owned();
    let start = tree.open_tag(node).start;
    let mut known = tree.attributes(node).into_iter();
    if let Some(known) = known.find(|known| known.local == "editAs") {
        let range = known.full_range;
        attributes.replace_range(range.start - start..range.end - start, "");
    }
    let rest = &attributes[1 + tree.qualified_name(node).len()..];
    patch.replace(
        tree.open_tag(node),
        format!("<{p}{name}{kind}{rest}{place}"),
    );
    for part in tree.elements(node) {
        if matches!(tree.local_name(part), "from" | "to" | "ext" | "pos") {
            patch.delete(tree.span(part));
        }
    }
    if let Some(inner) = tree.inner(node) {
        let end = tree.span(node).end;
        patch.replace(inner.end..end, format!("</{p}{name}>"));
    }
}
