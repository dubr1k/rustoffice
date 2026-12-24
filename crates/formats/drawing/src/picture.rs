//! Замена одной ссылки в простом встроенном растровом рисунке.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_shapes::Correction;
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

pub fn correction(tree: &XmlTree, blip: NodeId) -> Correction {
    let Some(node) = tree.child(blip, ns::DRAWING, "lum") else {
        return Correction::default();
    };
    let part = |name: &str| {
        crate::look::share(tree, node, name)
            .unwrap_or_default()
            .clamp(-100000, 100000)
    };
    Correction {
        brightness: part("bright"),
        contrast: part("contrast"),
    }
}

pub fn correction_xml(value: Correction, prefix: &str) -> String {
    if value == Correction::default() {
        return String::new();
    }
    format!(
        r#"<{prefix}lum bright="{}" contrast="{}"/>"#,
        value.brightness, value.contrast
    )
}

/// Для повторяющихся преобразований порядок важен. Не сворачиваем их в одно.
pub fn patch_correction(
    tree: &XmlTree,
    object: NodeId,
    value: Correction,
    patch: &mut Patch,
) -> Option<()> {
    let mut blips = tree.descendants_named(object, ns::DRAWING, "blip");
    let blip = blips.next()?;
    if !value.valid() || blips.next().is_some() {
        return None;
    }
    let mut nodes = tree.children_named(blip, ns::DRAWING, "lum");
    if let Some(node) = nodes.next() {
        if nodes.next().is_some() {
            return None;
        }
        if value == Correction::default() {
            if tree.elements(node).next().is_some()
                || tree
                    .attributes(node)
                    .iter()
                    .any(|a| !matches!(a.local, "bright" | "contrast"))
            {
                return None;
            }
            patch.delete(tree.span(node));
        } else {
            patch.set_attribute(tree, node, "bright", Some(&value.brightness.to_string()));
            patch.set_attribute(tree, node, "contrast", Some(&value.contrast.to_string()));
        }
    } else {
        let xml = correction_xml(value, tree.prefix(blip));
        if let Some(inner) = tree.inner(blip) {
            let at = tree
                .child(blip, ns::DRAWING, "extLst")
                .map_or(inner.end, |node| tree.span(node).start);
            patch.insert(at, xml);
        } else {
            let mut children = crate::children::Children::new(tree, blip, &["lum", "extLst"]);
            children.set(&["lum"], xml);
            children.write(patch);
        }
    }
    Some(())
}
