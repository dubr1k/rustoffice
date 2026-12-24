//! Замена одной ссылки в простом встроенном растровом рисунке.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use std::ops::Range;

/// У связанного рисунка и векторного изображения с запасным растром
/// подмена одного embed не гарантирует, что Office покажет новые байты.
pub fn raster_embed(tree: &XmlTree, node: NodeId) -> Option<Range<usize>> {
    let mut images = tree.descendants_named(node, ns::DRAWING, "blip");
    let blip = images.next()?;
    if images.next().is_some()
        || tree.attribute_ns(blip, ns::REL, "link").is_some()
        || tree.descendants(blip).any(|n| {
            tree.local_name(n) == "svgBlip"
                || tree.attributes(n).iter().any(|a| a.namespace == ns::REL)
        })
    {
        return None;
    }
    let parent = tree.parent(blip)?;
    if tree.local_name(parent) != "blipFill" || tree.child(parent, ns::DRAWING, "tile").is_some() {
        return None;
    }
    tree.attributes(blip)
        .into_iter()
        .find(|a| a.namespace == ns::REL && a.local == "embed")
        .map(|a| a.value_range)
}
