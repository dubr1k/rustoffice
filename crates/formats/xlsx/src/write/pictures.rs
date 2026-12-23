//! Запись рисунков листа.

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_codecs::{Patch, raster};
use ro_drawing::look::crop_xml;
use ro_opc::{Package, ns};
use ro_sheets::{ChartAnchor, SheetPicture};

use super::drawing::{RELATIONS, emu, place, replace_place};
use super::parts::free_part;
use crate::XlsxError;
use crate::read::drawing::SHEET_DRAWING;
use crate::read::pictures::picture;
use crate::text::escape_marks;

/// Совпадают ли рисунки. Номера в файл не попадают.
pub(super) fn is_same(a: &[SheetPicture], b: &[SheetPicture]) -> bool {
    let is_pair = |(a, b): (&SheetPicture, &SheetPicture)| a.origin == b.origin && looks_same(a, b);
    a.len() == b.len() && a.iter().zip(b).all(is_pair)
}

/// Совпадает ли записанный рисунок с задуманным.
pub(super) fn looks_same(a: &SheetPicture, b: &SheetPicture) -> bool {
    (&a.name, &a.description) == (&b.name, &b.description)
        && (a.anchor, a.placement) == (b.anchor, b.placement)
        && (a.crop, a.rotation, a.flips) == (b.crop, b.rotation, b.flips)
}

/// Меняет и убирает прежние рисунки. Возвращает отношения убранных.
pub(super) fn change(
    drawing: &XmlTree,
    nodes: &[NodeId],
    known: &[SheetPicture],
    wanted: &[SheetPicture],
    patch: &mut Patch,
) -> Vec<String> {
    let mut gone = Vec::new();
    for old in known {
        let Some(node) = old.origin.and_then(|at| nodes.get(at)).copied() else {
            continue;
        };
        match wanted.iter().find(|new| new.origin == old.origin) {
            Some(new) => update(drawing, node, old, new, patch),
            None => {
                patch.delete(drawing.span(node));
                gone.extend(picture(drawing, node).map(|raw| raw.image));
            }
        }
    }
    gone
}

/// Запись нового рисунка с номером `id`.
pub(super) fn add(
    package: &mut Package,
    part: &str,
    new: &SheetPicture,
    id: u32,
) -> Result<String, XlsxError> {
    let relation = media(package, part, new)?;
    Ok(item(new, id, &relation))
}

/// Отношение к изображению. Одинаковые данные записаны один раз.
fn media(package: &mut Package, part: &str, new: &SheetPicture) -> Result<String, XlsxError> {
    let bytes = new.data.as_ref().map(|data| data.0.clone());
    let bytes = bytes.ok_or_else(|| XlsxError::Verification {
        address: new.name.clone(),
    })?;
    let same = package
        .part_names()
        .filter(|name| name.starts_with("xl/media/"))
        .find(|name| package.part(name).is_ok_and(|own| own == bytes.as_ref()))
        .map(str::to_owned);
    let name = match same {
        Some(name) => name,
        None => {
            let (extension, kind) = kind(&bytes);
            let name = free_part(package, "xl/media/image", extension);
            package.add_media(&name, kind, bytes)?;
            name
        }
    };
    let relationships = package.relationships(part)?.into_iter();
    let mut same = relationships.filter(|own| own.is_kind("image") && own.target == name);
    Ok(match same.next() {
        Some(known) => known.id,
        None => package.add_relationship(part, &format!("{RELATIONS}/image"), &name)?,
    })
}

/// Расширение и вид изображения. Рисунки Windows приходят из старых книг.
fn kind(bytes: &[u8]) -> (&'static str, &'static str) {
    match raster::sniff(bytes) {
        Some("png") => ("png", "image/png"),
        Some("gif") => ("gif", "image/gif"),
        Some("bmp") => ("bmp", "image/bmp"),
        Some("tiff") => ("tiff", "image/tiff"),
        Some("emf") => ("emf", "image/x-emf"),
        Some("wmf") => ("wmf", "image/x-wmf"),
        _ => ("jpeg", "image/jpeg"),
    }
}

fn update(tree: &XmlTree, node: NodeId, old: &SheetPicture, new: &SheetPicture, patch: &mut Patch) {
    if old.description != new.description {
        let mut inside = tree.descendants(node);
        if let Some(own) = inside.find(|node| tree.local_name(*node) == "cNvPr") {
            let text = Some(new.description.as_str()).filter(|text| !text.is_empty());
            patch.set_attribute(tree, own, "descr", text);
        }
    }
    if old.anchor == new.anchor {
        return;
    }
    replace_place(tree, node, &new.anchor, new.placement, patch);
}

fn item(new: &SheetPicture, id: u32, relation: &str) -> String {
    let p = "xdr:";
    let (name, kind, place) = place(p, &new.anchor, new.placement);
    let (width, height) = match new.anchor {
        ChartAnchor::Sized { width, height, .. } => (emu(width), emu(height)),
        // Размер по ячейкам посчитает сам Excel.
        ChartAnchor::Cells { .. } => (0, 0),
    };
    // Рамка на боку записывается до поворота.
    let (width, height) = match new.is_sideways() {
        true => (height, width),
        false => (width, height),
    };
    let mut turn = String::new();
    if new.rotation != 0 {
        turn.push_str(&format!(" rot=\"{}\"", new.rotation));
    }
    if new.flips.0 {
        turn.push_str(" flipH=\"1\"");
    }
    if new.flips.1 {
        turn.push_str(" flipV=\"1\"");
    }
    let crop = crop_xml(new.crop.into(), "a:");
    let title = escape_attribute(&new.name);
    let label = escape_marks(&new.description);
    let label = match label.is_empty() {
        true => String::new(),
        false => format!(" descr=\"{}\"", escape_attribute(&label)),
    };
    format!(
        "<xdr:{name} xmlns:xdr=\"{SHEET_DRAWING}\" xmlns:a=\"{}\"{kind}>{place}<xdr:pic>\
         <xdr:nvPicPr><xdr:cNvPr id=\"{id}\" name=\"{title}\"{label}/><xdr:cNvPicPr><a:picLocks noChangeAspect=\"1\"/></xdr:cNvPicPr></xdr:nvPicPr>\
         <xdr:blipFill><a:blip xmlns:r=\"{RELATIONS}\" r:embed=\"{relation}\"/>{crop}<a:stretch><a:fillRect/></a:stretch></xdr:blipFill>\
         <xdr:spPr><a:xfrm{turn}><a:off x=\"0\" y=\"0\"/><a:ext cx=\"{width}\" cy=\"{height}\"/></a:xfrm><a:prstGeom prst=\"rect\"><a:avLst/></a:prstGeom></xdr:spPr>\
         </xdr:pic><xdr:clientData/></xdr:{name}>",
        ns::DRAWING
    )
}
