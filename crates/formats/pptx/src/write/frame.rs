//! Положение фигуры.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Phrase;
use ro_opc::ns;
use ro_slides::Frame;

use crate::PptxError;
use crate::read::shapes::{corners, transform};

/// Меняет записанное положение. Унаследованное добавляет вызывающий.
pub(super) fn write(
    tree: &XmlTree,
    node: NodeId,
    frame: Frame,
    patch: &mut Patch,
) -> Result<(), PptxError> {
    let known = transform(tree, node).ok_or_else(unsupported)?;
    write_at(tree, known, frame, patch).ok_or_else(unsupported)
}

/// Меняет готовый узел положения.
fn write_at(tree: &XmlTree, known: NodeId, frame: Frame, patch: &mut Patch) -> Option<()> {
    let offset = tree.child(known, ns::DRAWING, "off")?;
    let size = tree.child(known, ns::DRAWING, "ext")?;
    let mut set = |node, name, value: i64| {
        patch.set_attribute(tree, node, name, Some(&value.to_string()));
    };
    set(offset, "x", frame.x);
    set(offset, "y", frame.y);
    set(size, "cx", frame.width);
    set(size, "cy", frame.height);
    if frame.rotation != 0 || tree.attribute(known, "rot").is_some() {
        set(known, "rot", frame.rotation);
    }
    for (name, flip) in [("flipH", frame.flips.0), ("flipV", frame.flips.1)] {
        if flip || tree.attribute(known, name).is_some() {
            set(known, name, i64::from(flip));
        }
    }
    Some(())
}

/// Двигает все записи объекта, который хранится в нескольких видах: для нового
/// PowerPoint и для старых программ.
pub(super) fn write_variants(
    tree: &XmlTree,
    nodes: &[NodeId],
    (from, to): (Frame, Frame),
    patch: &mut Patch,
) -> Result<(), PptxError> {
    let mut is_moved = false;
    for node in nodes {
        // Рукописный ввод хранит положение в собственном пространстве имён.
        let own = tree.elements(*node);
        let own = own.into_iter().find(|own| tree.local_name(*own) == "xfrm");
        let Some(known) = own.or_else(|| transform(tree, *node)) else {
            continue;
        };
        let Some(before) = corners(tree, known, "off", "ext") else {
            continue;
        };
        let after = follow(before, from, to);
        is_moved |= write_at(tree, known, after, patch).is_some();
    }
    match is_moved {
        true => Ok(()),
        false => Err(unsupported()),
    }
}

/// Рамка `own`, которая повторяет изменение рамки `from` на `to`.
fn follow(own: Frame, from: Frame, to: Frame) -> Frame {
    if own == from {
        return to;
    }
    let scale = |value: i64, before: i64, after: i64| match before {
        0 => value,
        before => (value as f64 * after as f64 / before as f64).round() as i64,
    };
    let frame = Frame {
        x: to.x + scale(own.x - from.x, from.width, to.width),
        y: to.y + scale(own.y - from.y, from.height, to.height),
        width: scale(own.width, from.width, to.width),
        height: scale(own.height, from.height, to.height),
        rotation: own.rotation + to.rotation - from.rotation,
        flips: (
            own.flips.0 != (from.flips.0 != to.flips.0),
            own.flips.1 != (from.flips.1 != to.flips.1),
        ),
    };
    frame.limited()
}

fn unsupported() -> PptxError {
    PptxError::Unsupported(Phrase::new(
        "перемещение фигуры этого вида",
        "moving a shape of this kind",
    ))
}

/// Меняет собственные координаты группы.
pub(super) fn write_space(tree: &XmlTree, node: NodeId, space: Frame, patch: &mut Patch) {
    let sides = [
        ("chOff", [("x", space.x), ("y", space.y)]),
        ("chExt", [("cx", space.width), ("cy", space.height)]),
    ];
    for (name, values) in sides {
        if let Some(node) = tree.child(node, ns::DRAWING, name) {
            for (name, value) in values {
                patch.set_attribute(tree, node, name, Some(&value.to_string()));
            }
        }
    }
}

/// Новое положение. `name` — `xfrm` или `p:xfrm` у таблиц.
pub(super) fn new(frame: Frame, p: &str, name: &str, space: Option<Frame>) -> String {
    let name = match name.contains(':') {
        true => name.to_owned(),
        false => format!("{p}{name}"),
    };
    let mut attributes = String::new();
    if frame.rotation != 0 {
        attributes.push_str(&format!(" rot=\"{}\"", frame.rotation));
    }
    if frame.flips.0 {
        attributes.push_str(" flipH=\"1\"");
    }
    if frame.flips.1 {
        attributes.push_str(" flipV=\"1\"");
    }
    let space = space.map_or(String::new(), |space| {
        format!(
            "<{p}chOff x=\"{}\" y=\"{}\"/><{p}chExt cx=\"{}\" cy=\"{}\"/>",
            space.x, space.y, space.width, space.height
        )
    });
    format!(
        "<{name}{attributes}><{p}off x=\"{}\" y=\"{}\"/><{p}ext cx=\"{}\" cy=\"{}\"/>{space}</{name}>",
        frame.x, frame.y, frame.width, frame.height
    )
}
