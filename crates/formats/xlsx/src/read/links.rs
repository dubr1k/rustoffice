//! Гиперссылки листа.

use ro_calc::Range;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Relationship, ns};
use ro_sheets::{Hyperlink, LinkTarget};

use crate::text::decode;

/// Ссылка и её запись в файле.
pub(crate) struct Known {
    pub node: NodeId,
    pub link: Hyperlink,
    /// Отношение с адресом.
    pub id: Option<String>,
}

pub(crate) fn read(tree: &XmlTree, relationships: &[Relationship]) -> Vec<Known> {
    let list = tree.child(tree.root(), ns::SHEET, "hyperlinks");
    let nodes = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SHEET, "hyperlink"));
    let known = nodes.filter_map(|node| {
        let range = Range::parse(&tree.attribute(node, "ref")?)?;
        let place = tree.attribute(node, "location").unwrap_or_default();
        let id = tree.attribute_ns(node, ns::REL, "id");
        let found = id
            .as_deref()
            .and_then(|id| relationships.iter().find(|known| known.id == id));
        let target = match found {
            Some(known) if place.is_empty() => LinkTarget::external(known.target.clone()),
            Some(known) => LinkTarget::external(format!("{}#{place}", known.target)),
            None if place.is_empty() => LinkTarget::Foreign(String::new()),
            None => LinkTarget::Place(place.into_owned()),
        };
        let tip = tree.attribute(node, "tooltip").unwrap_or_default();
        Some(Known {
            node,
            link: Hyperlink {
                range,
                target,
                tip: decode(&tip).into_owned(),
            },
            id: id.map(|id| id.into_owned()),
        })
    });
    known.collect()
}
