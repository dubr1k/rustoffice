//! Поворот, отражение и обрезка рисунка в DrawingML.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::PictureLook;

use crate::read::inline::{EMU, picture_extents};

const WP: &str = "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
const PIC: &str = "http://schemas.openxmlformats.org/drawingml/2006/picture";
const SIDES: [&str; 4] = ["l", "t", "r", "b"];

/// Доля в стотысячных: числом или с процентом, как в строгом варианте формата.
fn share(text: &str) -> Option<i32> {
    match text.strip_suffix('%') {
        Some(percent) => {
            let value = percent.trim().parse::<f64>().ok()? * 1000.0;
            (value.abs() <= 1e9).then_some(value.round() as i32)
        }
        None => text.parse().ok(),
    }
}

/// Преобразование единственного рисунка. У группы и фигуры его нет.
fn transform(tree: &XmlTree, drawing: NodeId) -> Option<NodeId> {
    let extent = *picture_extents(tree, drawing)?.last()?;
    tree.parent(extent)
}

pub(crate) fn read(tree: &XmlTree, drawing: NodeId) -> PictureLook {
    let mut look = PictureLook::default();
    let Some(transform) = transform(tree, drawing) else {
        return look;
    };
    let is_on = |name: &str| {
        let value = tree.attribute(transform, name);
        value.is_some_and(|value| crate::read::is_on(Some(&value)))
    };
    look.flips = (is_on("flipH"), is_on("flipV"));
    let rotation = tree.attribute(transform, "rot");
    look.rotation = rotation
        .and_then(|value| value.parse::<i64>().ok())
        .map_or(0, |value| value.rem_euclid(21_600_000));
    if let Some(source) = tree
        .descendants_named(drawing, ns::DRAWING, "srcRect")
        .next()
    {
        look.crop = SIDES.map(|side| {
            let value = tree.attribute(source, side);
            value.and_then(|value| share(&value)).unwrap_or(0)
        });
    }
    if let Some(blip) = tree.descendants_named(drawing, ns::DRAWING, "blip").next() {
        look.correction = ro_drawing::picture::correction(tree, blip);
    }
    look
}

/// Поля обрезки для `a:srcRect`.
fn sides(look: PictureLook) -> Vec<(&'static str, i32)> {
    let sides = SIDES.into_iter().zip(look.crop);
    sides.filter(|(_, value)| *value != 0).collect()
}

/// Обрезка нового рисунка.
pub(crate) fn source(look: PictureLook) -> String {
    let sides = sides(look);
    if sides.is_empty() {
        return String::new();
    }
    let sides = sides
        .into_iter()
        .map(|(name, value)| format!(" {name}=\"{value}\""));
    format!("<a:srcRect{}/>", sides.collect::<String>())
}

/// Атрибуты поворота нового рисунка.
pub(crate) fn turn(look: PictureLook) -> String {
    let mut output = String::new();
    if look.rotation != 0 {
        output.push_str(&format!(" rot=\"{}\"", look.rotation));
    }
    for (name, is_on) in [("flipH", look.flips.0), ("flipV", look.flips.1)] {
        if is_on {
            output.push_str(&format!(" {name}=\"1\""));
        }
    }
    output
}

/// Запас вокруг рамки, в который входит повёрнутый рисунок.
pub(crate) fn effect(look: PictureLook, size: (f32, f32)) -> String {
    let shown = look.bounds(size);
    let side = |shown: f32, own: f32| (((shown - own) / 2.0).max(0.0) * EMU).round() as u32;
    let (x, y) = (side(shown.0, size.0), side(shown.1, size.1));
    if (x, y) == (0, 0) {
        return String::new();
    }
    format!("<wp:effectExtent l=\"{x}\" t=\"{y}\" r=\"{x}\" b=\"{y}\"/>")
}

/// Меняет вид рисунка из файла. `None` — запись устроена иначе.
pub(crate) fn patch(
    tree: &XmlTree,
    drawing: NodeId,
    (look, size): (PictureLook, (f32, f32)),
    is_resized: bool,
    patch: &mut Patch,
) -> Option<()> {
    let known = read(tree, drawing);
    let is_turned = (known.rotation, known.flips) != (look.rotation, look.flips);
    if is_turned {
        let node = transform(tree, drawing)?;
        let flag = |is_on: bool| is_on.then_some("1");
        let rotation = look.rotation.to_string();
        let rotation = (look.rotation != 0).then_some(rotation.as_str());
        patch.set_attribute(tree, node, "rot", rotation);
        patch.set_attribute(tree, node, "flipH", flag(look.flips.0));
        patch.set_attribute(tree, node, "flipV", flag(look.flips.1));
    }
    if known.correction != look.correction {
        ro_drawing::picture::patch_correction(tree, drawing, look.correction, patch)?;
    }
    if known.crop != look.crop {
        crop(tree, drawing, look, patch)?;
    }
    if is_turned || (is_resized && look.rotation != 0) {
        margins(tree, drawing, effect(look, size), patch)?;
    }
    Some(())
}

fn crop(tree: &XmlTree, drawing: NodeId, look: PictureLook, patch: &mut Patch) -> Option<()> {
    let blip = tree
        .descendants_named(drawing, ns::DRAWING, "blip")
        .next()?;
    let fill = tree.parent(blip)?;
    if !tree.is(fill, PIC, "blipFill") {
        return None;
    }
    if let Some(known) = tree.child(fill, ns::DRAWING, "srcRect") {
        for (name, value) in SIDES.into_iter().zip(look.crop) {
            let value = (value != 0).then(|| value.to_string());
            patch.set_attribute(tree, known, name, value.as_deref());
        }
        return Some(());
    }
    let sides = sides(look);
    let attributes: String = sides
        .iter()
        .map(|(name, value)| format!(" {name}=\"{value}\""))
        .collect();
    let prefix = tree.prefix(blip);
    patch.insert(
        tree.span(blip).end,
        format!("<{prefix}srcRect{attributes}/>"),
    );
    Some(())
}

/// Запас вокруг рамки стоит сразу за её размером.
pub(crate) fn margins(
    tree: &XmlTree,
    drawing: NodeId,
    xml: String,
    patch: &mut Patch,
) -> Option<()> {
    let holder = tree.elements(drawing).next()?;
    let extent = tree.child(holder, WP, "extent")?;
    if !tree.qualified_name(extent).starts_with("wp:") {
        return None;
    }
    match tree.child(holder, WP, "effectExtent") {
        Some(known) if xml.is_empty() => {
            let zero = r#"<wp:effectExtent l="0" t="0" r="0" b="0"/>"#;
            patch.replace(tree.span(known), zero);
        }
        Some(known) => patch.replace(tree.span(known), xml),
        None => patch.insert(tree.span(extent).end, xml),
    }
    Some(())
}
