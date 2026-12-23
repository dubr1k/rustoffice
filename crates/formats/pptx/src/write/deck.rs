//! Список слайдов в `presentation.xml`, секции и произвольные показы.

use std::collections::HashMap;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_slides::{Presentation, SlideId};

use super::parts::Parts;
use super::{sections, shows};
use crate::PptxError;
use crate::read::{number, slide_id};
use ro_drawing::children::Children;

/// Порядок внутри `presentation`.
pub(super) const ORDER: &[&str] = &[
    "sldMasterIdLst",
    "notesMasterIdLst",
    "handoutMasterIdLst",
    "sldIdLst",
    "sldSz",
    "notesSz",
    "smartTags",
    "embeddedFontLst",
    "custShowLst",
    "photoAlbum",
    "custDataLst",
    "kinsoku",
    "defaultTextStyle",
    "modifyVerifier",
    "extLst",
];

/// Записывает новый порядок слайдов, секции и произвольные показы. `slides` — номер и отношение
/// каждого слайда, `None` — состав слайдов прежний.
pub(super) fn write(
    parts: &mut Parts<'_>,
    main: &str,
    deck: &Presentation,
    slides: Option<&[(SlideId, String)]>,
) -> Result<(), PptxError> {
    let tree = parts.package.xml(main)?;
    let mut patch = Patch::new();
    if let Some(slides) = slides {
        order(&tree, slides, &mut patch);
    }
    let known = match slides {
        Some(slides) => slides.iter().cloned().collect(),
        None => relations(&tree),
    };
    shows::write(&tree, main, deck, &known, &mut patch)?;
    sections::write(&tree, main, deck, &mut patch)?;
    parts.package.patch(main, patch)?;
    slides.map_or(Ok(()), |slides| counts(parts, slides.len()))
}

fn order(tree: &XmlTree, slides: &[(SlideId, String)], patch: &mut Patch) {
    let root = tree.root();
    let p = tree.prefix(root).to_owned();
    let r = tree
        .prefix_for(root, ns::REL)
        .unwrap_or_else(|| "r:".to_owned());
    let list = tree.child(root, ns::SLIDE, "sldIdLst");
    let known: HashMap<u32, NodeId> = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SLIDE, "sldId"))
        .filter_map(|node| Some((number(tree, node, "id")?, node)))
        .collect();
    let items: String = slides
        .iter()
        .map(|(id, relation)| {
            let same = known.get(&id.0).filter(|node| {
                tree.attribute_ns(**node, ns::REL, "id").as_deref() == Some(relation)
            });
            same.map_or_else(
                || format!("<{p}sldId id=\"{}\" {r}id=\"{relation}\"/>", id.0),
                |node| tree.raw(*node).to_owned(),
            )
        })
        .collect();
    let xml = match items.is_empty() {
        true => String::new(),
        false => format!("<{p}sldIdLst>{items}</{p}sldIdLst>"),
    };
    let mut children = Children::new(tree, root, ORDER);
    children.set(&["sldIdLst"], xml);
    children.write(patch);
}

/// Отношения слайдов, состав которых не менялся.
fn relations(tree: &XmlTree) -> HashMap<SlideId, String> {
    let list = tree.child(tree.root(), ns::SLIDE, "sldIdLst");
    let nodes = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SLIDE, "sldId"));
    let known = nodes.enumerate().filter_map(|(index, node)| {
        let relation = tree.attribute_ns(node, ns::REL, "id")?;
        Some((slide_id(tree, node, index), relation.into_owned()))
    });
    known.collect()
}

/// Сведения о файле хранят число слайдов и их заголовки. Заголовок удалённого
/// слайда в файле остаться не должен.
fn counts(parts: &mut Parts<'_>, count: usize) -> Result<(), PptxError> {
    const PROPERTIES: &str =
        "http://schemas.openxmlformats.org/officeDocument/2006/extended-properties";
    let Some(part) = parts.package.related("", "extended-properties")? else {
        return Ok(());
    };
    if !parts.package.contains(&part) {
        return Ok(());
    }
    let tree = parts.package.xml(&part)?;
    let mut patch = Patch::new();
    for name in ["TitlesOfParts", "HeadingPairs"] {
        if let Some(node) = tree.child(tree.root(), PROPERTIES, name) {
            patch.delete(tree.span(node));
        }
    }
    let node = tree.child(tree.root(), PROPERTIES, "Slides");
    if let Some(inner) = node.and_then(|node| tree.inner(node)) {
        patch.replace(inner, count.to_string());
    }
    parts.package.patch(&part, patch)?;
    Ok(())
}
