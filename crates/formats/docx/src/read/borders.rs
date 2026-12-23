//! Чтение прямого оформления границ таблицы.
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::TableBorders;

pub(crate) const SIDES: [&str; 6] = ["top", "left", "bottom", "right", "insideH", "insideV"];

/// Разбираем полный набор одинарных и скрытых линий.
/// Размер и цвет при этом могут различаться: они остаются у исходных сторон.
pub(crate) fn read(tree: &XmlTree, table: NodeId) -> TableBorders {
    use TableBorders::*;
    let mut properties = tree.children_named(table, ns::WORD, "tblPr");
    let Some(properties_node) = properties.next() else {
        return Inherited;
    };
    if properties.next().is_some() {
        return Custom;
    }
    let mut groups = tree.children_named(properties_node, ns::WORD, "tblBorders");
    let Some(group) = groups.next() else {
        return Inherited;
    };
    if groups.next().is_some() || tree.elements(group).count() != SIDES.len() {
        return Custom;
    }
    let mut result = [false; 6];
    for (index, name) in SIDES.into_iter().enumerate() {
        result[index] = match super::child_value(tree, group, name).as_deref() {
            Some("single") => true,
            Some("none" | "nil") => false,
            _ => return Custom,
        };
    }
    TableBorders::from_sides(result)
}

pub(crate) fn styles(tree: &XmlTree, table: NodeId) -> [ro_writer::BorderStyle; 6] {
    SIDES.map(|name| {
        let side = tree.path(table, ns::WORD, &["tblPr", "tblBorders", name]);
        side.map_or_else(Default::default, |node| style(tree, node))
    })
}

/// Цвет и толщина одной линии.
pub(super) fn style(tree: &XmlTree, node: NodeId) -> ro_writer::BorderStyle {
    let mut style = ro_writer::BorderStyle::default();
    let attr = |key| tree.attribute_ns(node, ns::WORD, key);
    style.protected = ["themeColor", "themeTint", "themeShade"]
        .into_iter()
        .any(|key| attr(key).is_some());
    if let Some(size) = attr("sz") {
        match size.parse::<u8>() {
            Ok(n @ 2..=96) => style.eighths = n,
            Ok(0) => {}
            _ => style.protected = true,
        }
    }
    if let Some(hex) = attr("color")
        && hex != "auto"
    {
        if hex.len() == 6
            && hex.bytes().all(|c| c.is_ascii_hexdigit())
            && let Ok(value) = u32::from_str_radix(&hex, 16)
        {
            let [_, r, g, b] = value.to_be_bytes();
            style.color = Some([r, g, b]);
        } else {
            style.protected = true;
        }
    }
    style
}
