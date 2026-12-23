//! Произвольные показы из `custShowLst` и настройка показа из `showPr`.

use std::collections::{HashMap, HashSet};

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, Relationship, ns};
use ro_slides::{CustomShow, ShowOptions, SlideId};

use super::{flag, number, related, target};
use crate::PptxError;

/// Записи произвольных показов.
pub(crate) fn nodes(tree: &XmlTree) -> Vec<NodeId> {
    let list = tree.child(tree.root(), ns::SLIDE, "custShowLst");
    let shows = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SLIDE, "custShow"));
    shows.collect()
}

/// Отношения слайдов показа по порядку.
pub(crate) fn entries(tree: &XmlTree, show: NodeId) -> Vec<String> {
    let list = tree.child(show, ns::SLIDE, "sldLst").into_iter();
    let slides = list.flat_map(|list| tree.children_named(list, ns::SLIDE, "sld"));
    slides
        .map(|node| tree.attribute_ns(node, ns::REL, "id").unwrap_or_default())
        .map(|id| id.into_owned())
        .collect()
}

/// `slides` — номера слайдов по их частям.
pub(super) fn read(
    package: &Package,
    tree: &XmlTree,
    relationships: &[Relationship],
    slides: &HashMap<String, SlideId>,
) -> Vec<CustomShow> {
    let nodes = nodes(tree);
    let mut taken: HashSet<u32> = HashSet::new();
    let known: HashSet<u32> = nodes
        .iter()
        .filter_map(|node| number(tree, *node, "id"))
        .collect();
    let mut free = (0..u32::MAX).filter(|id| !known.contains(id));
    let shows = nodes.iter().map(|node| {
        // Повтор номера получает свободный: правка должна попасть в один показ.
        let id = number(tree, *node, "id").filter(|id| taken.insert(*id));
        let own = entries(tree, *node).into_iter();
        let own = own.filter_map(|id| target(package, relationships, &id));
        let name = tree.attribute(*node, "name").unwrap_or_default();
        CustomShow {
            id: id.or_else(|| free.next()).unwrap_or_default(),
            name: name.into_owned(),
            slides: own.filter_map(|part| slides.get(&part).copied()).collect(),
        }
    });
    shows.collect()
}

/// Настройка показа. Показ, которого в файле нет, не выбирается.
pub(super) fn options(
    package: &Package,
    main: &str,
    shows: &[CustomShow],
) -> Result<ShowOptions, PptxError> {
    let mut output = ShowOptions::default();
    let Some(part) = related(package, main, "presProps")? else {
        return Ok(output);
    };
    let tree = package.xml(&part)?;
    let Some(node) = tree.child(tree.root(), ns::SLIDE, "showPr") else {
        return Ok(output);
    };
    output.loops = flag(&tree, node, "loop") == Some(true);
    output.uses_timings = flag(&tree, node, "useTimings") != Some(false);
    output.plays_voice = flag(&tree, node, "showNarration") == Some(true);
    let custom = tree.child(node, ns::SLIDE, "custShow");
    let custom = custom.and_then(|node| number(&tree, node, "id"));
    output.custom = custom.filter(|id| shows.iter().any(|show| show.id == *id));
    Ok(output)
}
