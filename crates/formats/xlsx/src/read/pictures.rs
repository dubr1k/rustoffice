//! Рисунок внутри привязки листа.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::drawing::SHEET_DRAWING;
use super::{flag, number};

pub(crate) struct Raw {
    pub name: String,
    pub description: String,
    /// Отношение, по которому лежит изображение.
    pub image: String,
    pub crop: [i32; 4],
    pub rotation: i64,
    pub flips: (bool, bool),
}

fn find(tree: &XmlTree, node: NodeId, name: &str) -> Option<NodeId> {
    let mut all = tree.descendants(node);
    all.find(|node| tree.local_name(*node) == name)
}

/// Доля стороны: `12500` или `12.5%`.
fn share(tree: &XmlTree, node: NodeId, name: &str) -> i32 {
    let Some(value) = tree.attribute(node, name) else {
        return 0;
    };
    let share = match value.trim().strip_suffix('%') {
        Some(percent) => percent.parse::<f64>().ok().map(|part| part * 1000.0),
        None => value.trim().parse::<f64>().ok(),
    };
    share.map_or(0, |share| share.round() as i32)
}

/// Свойства рисунка. `None`, если в привязке фигура, группа или изображение,
/// которое лежит вне файла.
pub(crate) fn picture(tree: &XmlTree, anchor: NodeId) -> Option<Raw> {
    let node = tree.child(anchor, SHEET_DRAWING, "pic")?;
    let own = find(tree, node, "cNvPr")?;
    let fill = tree.child(node, SHEET_DRAWING, "blipFill")?;
    let image = tree.attribute_ns(find(tree, fill, "blip")?, ns::REL, "embed")?;
    let source = find(tree, fill, "srcRect");
    let side = |name| source.map_or(0, |node| share(tree, node, name));
    let place = tree.child(node, SHEET_DRAWING, "spPr");
    let place = place.and_then(|node| find(tree, node, "xfrm"));
    let is_on = |name| place.and_then(|node| flag(tree, node, name)) == Some(true);
    let read = |name| tree.attribute(own, name).unwrap_or_default().into_owned();
    Some(Raw {
        name: read("name"),
        description: read("descr"),
        image: image.into_owned(),
        crop: [side("l"), side("t"), side("r"), side("b")],
        rotation: place
            .and_then(|node| number(tree, node, "rot"))
            .unwrap_or(0),
        flips: (is_on("flipH"), is_on("flipV")),
    })
}
