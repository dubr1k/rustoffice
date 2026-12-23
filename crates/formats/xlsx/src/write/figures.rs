//! Запись фигур и надписей листа.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_drawing::diagram::{self, Ids};
use ro_drawing::figure::{change_look, change_text, look_at_xml, look_xml, piece, text_xml};
use ro_i18n::Phrase;
use ro_opc::{Package, ns};
use ro_sheets::figures::{Art, Figure, Part};
use ro_sheets::{ChartAnchor, Corner, SheetFigure, SheetLayout};

use super::drawing::{place, replace_place};
use crate::XlsxError;
use crate::read::drawing::{EMU, SHEET_DRAWING, extent};
use crate::read::figures::{drawn, naming};
use crate::text::escape_marks;

const DIAGRAM: Phrase = Phrase::new(
    "схему SmartArt не удалось записать",
    "the SmartArt diagram could not be written",
);

/// Совпадают ли фигуры. Номера в файл не попадают.
pub(super) fn is_same(a: &[SheetFigure], b: &[SheetFigure]) -> bool {
    let is_pair = |(a, b): (&SheetFigure, &SheetFigure)| {
        a.origin == b.origin
            && a.art == b.art
            && (&a.name, &a.description, a.anchor, a.placement)
                == (&b.name, &b.description, b.anchor, b.placement)
    };
    a.len() == b.len() && a.iter().zip(b).all(is_pair)
}

/// Совпадает ли записанная фигура с задуманной.
pub(super) fn looks_same(a: &SheetFigure, b: &SheetFigure) -> bool {
    a.art.is_same(&b.art)
        && (&a.name, &a.description, a.anchor, a.placement)
            == (&b.name, &b.description, b.anchor, b.placement)
}

/// Меняет и убирает прежние фигуры. Возвращает отношения убранных.
pub(super) fn change(
    (package, part): (&mut Package, &str),
    (drawing, nodes): (&XmlTree, &[NodeId]),
    [known, wanted]: [&[SheetFigure]; 2],
    patch: &mut Patch,
) -> Result<Vec<String>, XlsxError> {
    let mut gone = Vec::new();
    for old in known {
        let Some(node) = old.origin.and_then(|at| nodes.get(at)).copied() else {
            continue;
        };
        let ids = old.art.diagram().and_then(|_| Ids::of(drawing, node));
        match wanted.iter().find(|new| new.origin == old.origin) {
            Some(new) => {
                update(drawing, node, old, new, patch);
                let sizes = [extent(&old.anchor), extent(&new.anchor)];
                let Some((ids, own)) = ids.zip(new.art.diagram()) else {
                    continue;
                };
                if old.art == new.art && sizes[0] == sizes[1] {
                    continue;
                }
                let next = diagram::change(package, (part, "xl"), &ids, own, sizes)?;
                let next = next.ok_or(XlsxError::Unsupported(DIAGRAM))?;
                let done = next.replace(drawing, node, patch);
                done.ok_or(XlsxError::Unsupported(DIAGRAM))?;
                gone.extend(unused(package, part, (drawing, nodes), &ids, Some(&next))?);
            }
            None => {
                if let Some(ids) = &ids {
                    gone.extend(unused(package, part, (drawing, nodes), ids, None)?);
                }
                patch.delete(drawing.span(node));
                for inner in drawing.descendants(node) {
                    let all = drawing.attributes(inner).into_iter();
                    let links = all.filter(|own| own.namespace == ns::REL);
                    gone.extend(links.map(|own| own.value.into_owned()));
                }
            }
        }
    }
    Ok(gone)
}

/// Отношения схемы, которую больше не показывает ни один объект.
fn unused(
    package: &Package,
    part: &str,
    (drawing, nodes): (&XmlTree, &[NodeId]),
    ids: &Ids,
    next: Option<&Ids>,
) -> Result<Vec<String>, XlsxError> {
    let same = nodes.iter().filter_map(|node| Ids::of(drawing, *node));
    Ok(match same.filter(|own| own.0[0] == ids.0[0]).count() {
        0 | 1 => diagram::outdated(package, part, ids, next)?,
        _ => Vec::new(),
    })
}

fn update(tree: &XmlTree, anchor: NodeId, old: &SheetFigure, new: &SheetFigure, patch: &mut Patch) {
    let Some(node) = drawn(tree, anchor) else {
        return;
    };
    if old.description != new.description
        && let Some(own) = naming(tree, node)
    {
        let text = Some(new.description.as_str()).filter(|text| !text.is_empty());
        patch.set_attribute(tree, own, "descr", text);
    }
    if old.anchor != new.anchor {
        replace_place(tree, anchor, &new.anchor, new.placement, patch);
    }
    let (Art::Figure(before), Art::Figure(after)) = (&old.art, &new.art) else {
        return;
    };
    if before == after {
        return;
    }
    if let Some(own) = piece(tree, node, "spPr") {
        let has_style = piece(tree, node, "style").is_some();
        change_look(tree, own, (before, after), has_style, patch);
    }
    if before.body == after.body {
        return;
    }
    if before.text() != after.text() && tree.attribute(node, "textlink").is_some() {
        // Иначе Excel снова взял бы текст из связанной ячейки.
        patch.set_attribute(tree, node, "textlink", Some(""));
    }
    let Some(body) = &after.body else {
        return;
    };
    match (piece(tree, node, "txBody"), &before.body) {
        (Some(own), Some(before)) => change_text(tree, own, (before, body), patch),
        _ => {
            let p = tree.prefix(node);
            let after = ["style", "spPr"]
                .iter()
                .find_map(|name| piece(tree, node, name));
            if let Some(after) = after {
                let text = text_xml(body, "a:");
                let names = format!(" xmlns:a=\"{}\"", ns::DRAWING);
                let xml = format!("<{p}txBody{names}>{text}</{p}txBody>");
                patch.insert(tree.span(after).end, xml);
            }
        }
    }
}

/// Рамка фигуры до поворота. Размер по ячейкам посчитает сам Excel.
fn size(new: &SheetFigure) -> (i64, i64) {
    let (width, height) = extent(&new.anchor).unwrap_or_default();
    match new.art.is_sideways() {
        true => (height, width),
        false => (width, height),
    }
}

/// Запись нового объекта. `id` — последний занятый номер.
pub(super) fn add(
    (package, part): (&mut Package, &str),
    (new, layout): (&SheetFigure, &SheetLayout),
    id: &mut u32,
) -> Result<Option<String>, XlsxError> {
    *id = id.saturating_add(1);
    let (name, kind, place) = place("xdr:", &new.anchor, new.placement);
    let title = escape_attribute(&new.name);
    let label = escape_marks(&new.description);
    let label = match label.is_empty() {
        true => String::new(),
        false => format!(" descr=\"{}\"", escape_attribute(&label)),
    };
    let naming = format!("<xdr:cNvPr id=\"{id}\" name=\"{title}\"{label}/>");
    let item = match (&new.art, extent(&new.anchor)) {
        (Art::Figure(figure), _) => shape(figure, &naming, &look_xml(figure, size(new), "a:")),
        (Art::Diagram(own), Some(size)) => {
            let Some(ids) = diagram::create(package, (part, "xl"), own, size)? else {
                return Ok(None);
            };
            format!(
                "<xdr:graphicFrame macro=\"\"><xdr:nvGraphicFramePr>{naming}<xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>\
                 <xdr:xfrm><a:off x=\"0\" y=\"0\"/><a:ext cx=\"0\" cy=\"0\"/></xdr:xfrm>{}</xdr:graphicFrame>",
                ids.graphic_xml()
            )
        }
        (Art::Group(parts), _) => {
            group(parts, (&naming, &new.name), whole(layout, &new.anchor), id)
        }
        _ => return Ok(None),
    };
    Ok(Some(format!(
        "<xdr:{name} xmlns:xdr=\"{SHEET_DRAWING}\" xmlns:a=\"{}\"{kind}>{place}{item}<xdr:clientData/></xdr:{name}>",
        ns::DRAWING
    )))
}

/// Размер объекта в EMU. Место по ячейкам считается по столбцам и строкам:
/// от сторон группы зависят места и наклон её частей.
fn whole(layout: &SheetLayout, anchor: &ChartAnchor) -> (i64, i64) {
    let (from, to) = match anchor {
        ChartAnchor::Sized { width, height, .. } => return units(*width, *height),
        ChartAnchor::Cells { from, to } => (from, to),
    };
    let left = |corner: &Corner| {
        let columns = (from.cell.column..corner.cell.column)
            .filter(|own| !layout.hidden_columns.contains(own))
            .map(|own| layout.widths.get(&own).unwrap_or(&layout.default_width));
        columns.sum::<f64>() + corner.x
    };
    let top = |corner: &Corner| {
        let rows = (from.cell.row..corner.cell.row)
            .map(|own| layout.heights.get(&own).unwrap_or(&layout.default_height));
        rows.sum::<f64>() + corner.y
    };
    units(left(to) - left(from), top(to) - top(from))
}

/// Пункты в EMU. У группы без ширины или высоты части не разместить.
fn units(width: f64, height: f64) -> (i64, i64) {
    let own = |points: f64| (points.max(1.0) * EMU).round() as i64;
    (own(width), own(height))
}

/// Группа. Вложенных групп нет: их части уже стоят на общем месте.
fn group(
    parts: &[Part],
    (naming, name): (&str, &str),
    (width, height): (i64, i64),
    id: &mut u32,
) -> String {
    let mut inside = String::new();
    for (index, part) in parts.iter().enumerate() {
        *id = id.saturating_add(1);
        let title = escape_attribute(&format!("{name} {}", index + 1));
        let naming = format!("<xdr:cNvPr id=\"{id}\" name=\"{title}\"/>");
        let own = |share: f64, whole: i64| (share * whole as f64).round() as i64;
        let frame = &part.frame;
        let look = look_at_xml(
            &part.figure,
            (own(frame.x, width), own(frame.y, height)),
            (own(frame.width, width), own(frame.height, height)),
            "a:",
        );
        inside.push_str(&shape(&part.figure, &naming, &look));
    }
    format!(
        "<xdr:grpSp><xdr:nvGrpSpPr>{naming}<xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm>\
         <a:off x=\"0\" y=\"0\"/><a:ext cx=\"{width}\" cy=\"{height}\"/>\
         <a:chOff x=\"0\" y=\"0\"/><a:chExt cx=\"{width}\" cy=\"{height}\"/></a:xfrm></xdr:grpSpPr>\
         {inside}</xdr:grpSp>"
    )
}

fn shape(figure: &Figure, naming: &str, look: &str) -> String {
    if figure.is_line {
        return format!(
            "<xdr:cxnSp macro=\"\"><xdr:nvCxnSpPr>{naming}<xdr:cNvCxnSpPr/></xdr:nvCxnSpPr>\
             <xdr:spPr>{look}</xdr:spPr></xdr:cxnSp>"
        );
    }
    let kind = match figure.is_text_box {
        true => " txBox=\"1\"",
        false => "",
    };
    let text = figure.body.as_ref().map_or(String::new(), |body| {
        format!("<xdr:txBody>{}</xdr:txBody>", text_xml(body, "a:"))
    });
    format!(
        "<xdr:sp macro=\"\" textlink=\"\"><xdr:nvSpPr>{naming}<xdr:cNvSpPr{kind}/></xdr:nvSpPr>\
         <xdr:spPr>{look}</xdr:spPr>{text}</xdr:sp>"
    )
}
