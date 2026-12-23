//! Фигуры, надписи, группы и схемы SmartArt внутри привязок листа.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::Styles;
use ro_drawing::diagram::{Ids, Store};
use ro_drawing::figure::{Reader, piece};
use ro_drawing::look::Context;
use ro_sheets::figures::Art;

use super::drawing::SHEET_DRAWING;
use super::flag;

/// Кегль текста без своего размера: таким Excel его и показывает.
pub(crate) const TEXT_SIZE: u32 = 1100;

/// Узел фигуры, соединителя, группы или рамки со схемой внутри привязки.
pub(crate) fn drawn(tree: &XmlTree, anchor: NodeId) -> Option<NodeId> {
    ["sp", "cxnSp", "grpSp", "graphicFrame"]
        .iter()
        .find_map(|name| tree.child(anchor, SHEET_DRAWING, name))
}

/// Узел `cNvPr` с именем и описанием.
pub(crate) fn naming(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    let mut parts = tree.elements(node);
    let own = parts.find(|own| tree.local_name(*own).starts_with("nv"))?;
    piece(tree, own, "cNvPr")
}

pub(super) struct Raw {
    pub name: String,
    pub description: String,
    pub art: Art,
}

/// `None` — фигуры нет, она скрыта или показать её нечем.
pub(super) fn figure(
    tree: &XmlTree,
    anchor: NodeId,
    styles: &Styles,
    resource: &dyn Fn(&str) -> Option<String>,
    (diagrams, size): (&Store, Option<(i64, i64)>),
) -> Option<Raw> {
    let node = drawn(tree, anchor)?;
    let own = naming(tree, node)?;
    if flag(tree, own, "hidden") == Some(true) {
        return None;
    }
    let reader = Reader {
        context: Context::new(tree, resource),
        styles,
        size: TEXT_SIZE,
        words: None,
    };
    let read = |name| tree.attribute(own, name).unwrap_or_default().into_owned();
    Some(Raw {
        name: read("name"),
        description: read("descr"),
        art: match Ids::of(tree, node) {
            Some(ids) => diagrams.read(&ids, styles, size)?.into(),
            None => reader.art(node)?,
        },
    })
}
