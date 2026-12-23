//! Запись секций в расширение `p14:sectionLst`.
//!
//! Каждая секция собирается из своего исходного XML, поэтому её незнакомые
//! атрибуты и расширения переезжают вместе с ней.

use std::collections::HashMap;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;
use ro_slides::Presentation;

use super::deck::ORDER;
use crate::PptxError;
use crate::read::{number, sections};
use ro_drawing::children::Children;

/// Расширение презентации, в котором PowerPoint хранит секции.
const EXTENSION: &str = "{521415D9-36F7-43E2-AB2F-B90AF26B5E84}";

pub(super) fn write(
    tree: &XmlTree,
    main: &str,
    deck: &Presentation,
    patch: &mut Patch,
) -> Result<(), PptxError> {
    let list = sections::list(tree);
    if deck.sections.is_empty() {
        // Список без секций создала не эта программа, он остаётся как есть.
        let has_own = |list: &NodeId| tree.child(*list, sections::SPACE, "section").is_some();
        if let Some(list) = list.filter(has_own) {
            remove(tree, list, patch);
        }
        return Ok(());
    }
    let Some(list) = list else {
        create(tree, deck, patch);
        return Ok(());
    };
    let nodes: Vec<NodeId> = tree
        .children_named(list, sections::SPACE, "section")
        .collect();
    let known: HashMap<u32, NodeId> = nodes
        .iter()
        .flat_map(|node| sections::entries(tree, *node))
        .filter_map(|entry| Some((number(tree, entry, "id")?, entry)))
        .collect();
    let p = tree.prefix(list);
    let mut written = Vec::with_capacity(deck.sections.len());
    let mut start = 0;
    for section in deck.sections.iter() {
        let slides = &deck.slides[start..start + section.count];
        start += section.count;
        let node = section.source.and_then(|index| nodes.get(index));
        let own = node.map_or(p, |node| tree.prefix(*node));
        let entries: String = slides
            .iter()
            .map(|slide| match known.get(&slide.id.0) {
                Some(entry) => tree.raw(*entry).to_owned(),
                None => format!("<{own}sldId id=\"{}\"/>", slide.id.0),
            })
            .collect();
        let entries = entry_list(own, &entries);
        let Some(node) = node else {
            written.push(element(own, &section.id, &section.name, &entries));
            continue;
        };
        let mut own = Patch::new();
        for (name, value) in [("name", &section.name), ("id", &section.id)] {
            if tree.attribute(*node, name).as_deref() != Some(value) {
                own.set_attribute(tree, *node, name, Some(value));
            }
        }
        let mut children = Children::new(tree, *node, &["sldIdLst", "extLst"]);
        children.set(&["sldIdLst"], entries);
        children.write(&mut own);
        let xml = own.apply_within(tree.source(), tree.span(*node));
        written.push(xml.map_err(|error| ro_opc::OpcError::Patch {
            part: main.to_owned(),
            error,
        })?);
    }
    let mut children = Children::new(tree, list, &["section", "extLst"]);
    children.set(&["section"], written.concat());
    children.write(patch);
    Ok(())
}

fn entry_list(p: &str, entries: &str) -> String {
    match entries.is_empty() {
        true => format!("<{p}sldIdLst/>"),
        false => format!("<{p}sldIdLst>{entries}</{p}sldIdLst>"),
    }
}

fn element(p: &str, id: &str, name: &str, entries: &str) -> String {
    let (id, name) = (escape_attribute(id), escape_attribute(name));
    format!("<{p}section name=\"{name}\" id=\"{id}\">{entries}</{p}section>")
}

/// Добавляет расширение в файл, где секций не было.
fn create(tree: &XmlTree, deck: &Presentation, patch: &mut Patch) {
    let root = tree.root();
    let p = tree.prefix(root);
    let mut start = 0;
    let mut body = String::new();
    for section in deck.sections.iter() {
        let slides = &deck.slides[start..start + section.count];
        start += section.count;
        let entries: String = slides
            .iter()
            .map(|slide| format!("<p14:sldId id=\"{}\"/>", slide.id.0))
            .collect();
        let entries = entry_list("p14:", &entries);
        body.push_str(&element("p14:", &section.id, &section.name, &entries));
    }
    let xml = format!(
        "<{p}ext uri=\"{EXTENSION}\"><p14:sectionLst xmlns:p14=\"{}\">{body}</p14:sectionLst></{p}ext>",
        sections::SPACE
    );
    let known = tree.child(root, ns::SLIDE, "extLst");
    match known.map(|known| (known, tree.inner(known))) {
        Some((_, Some(inner))) => patch.insert(inner.start, xml),
        Some((known, None)) => {
            patch.replace(tree.span(known), format!("<{p}extLst>{xml}</{p}extLst>"))
        }
        None => {
            let mut children = Children::new(tree, root, ORDER);
            children.set(&["extLst"], format!("<{p}extLst>{xml}</{p}extLst>"));
            children.write(patch);
        }
    }
}

/// Убирает список вместе с опустевшими обёртками.
fn remove(tree: &XmlTree, list: NodeId, patch: &mut Patch) {
    let mut target = list;
    while let Some(parent) = tree.parent(target) {
        let is_wrapper = parent != tree.root()
            && matches!(tree.local_name(parent), "ext" | "extLst")
            && tree.elements(parent).count() == 1;
        if !is_wrapper {
            break;
        }
        target = parent;
    }
    patch.delete(tree.span(target));
}
