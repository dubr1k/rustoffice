//! Запись произвольных показов и настройки показа.
//!
//! Известный показ собирается из своего исходного XML, поэтому его расширения
//! остаются в файле.

use std::collections::HashMap;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_drawing::children::Children;
use ro_opc::ns;
use ro_slides::{CustomShow, Presentation, ShowOptions, SlideId};

use super::deck::ORDER;
use super::parts::Parts;
use crate::PptxError;
use crate::read::{number, related, shows};

/// Порядок внутри `presentationPr`.
const PROPERTIES: &[&str] = &["htmlPubPr", "webPr", "prnPr", "showPr", "clrMru", "extLst"];
/// Порядок внутри `showPr`.
const SETTINGS: &[&str] = &[
    "present", "browse", "kiosk", "sldAll", "sldRg", "custShow", "penClr", "extLst",
];

/// `relations` — отношение каждого слайда.
pub(super) fn write(
    tree: &XmlTree,
    main: &str,
    deck: &Presentation,
    relations: &HashMap<SlideId, String>,
    patch: &mut Patch,
) -> Result<(), PptxError> {
    let entries = |show: &CustomShow| -> Vec<String> {
        let slides = show.slides.iter();
        slides.filter_map(|id| relations.get(id).cloned()).collect()
    };
    let nodes = shows::nodes(tree);
    let mut wanted = deck.custom_shows.iter();
    let is_kept = nodes.len() == deck.custom_shows.len()
        && nodes.iter().all(|node| {
            wanted.next().is_some_and(|show| {
                number(tree, *node, "id") == Some(show.id)
                    && tree.attribute(*node, "name").as_deref() == Some(&show.name)
                    && shows::entries(tree, *node) == entries(show)
            })
        });
    if is_kept {
        return Ok(());
    }
    let root = tree.root();
    let p = tree.prefix(root);
    let r = ns::REL;
    let mut written = Vec::with_capacity(deck.custom_shows.len());
    for show in deck.custom_shows.iter() {
        let own = |node: &&NodeId| number(tree, **node, "id") == Some(show.id);
        let node = nodes.iter().find(own).copied();
        let p = node.map_or(p, |node| tree.prefix(node));
        let slides: String = entries(show)
            .iter()
            .map(|id| {
                format!(
                    "<{p}sld xmlns:r=\"{r}\" r:id=\"{}\"/>",
                    escape_attribute(id)
                )
            })
            .collect();
        let slides = format!("<{p}sldLst>{slides}</{p}sldLst>");
        let Some(node) = node else {
            let name = escape_attribute(&show.name);
            let id = show.id;
            written.push(format!(
                "<{p}custShow name=\"{name}\" id=\"{id}\">{slides}</{p}custShow>"
            ));
            continue;
        };
        let mut own = Patch::new();
        if tree.attribute(node, "name").as_deref() != Some(&show.name) {
            own.set_attribute(tree, node, "name", Some(&show.name));
        }
        let mut children = Children::new(tree, node, &["sldLst", "extLst"]);
        children.set(&["sldLst"], slides);
        children.write(&mut own);
        let xml = own.apply_within(tree.source(), tree.span(node));
        written.push(xml.map_err(|error| ro_opc::OpcError::Patch {
            part: main.to_owned(),
            error,
        })?);
    }
    let xml = match written.is_empty() {
        true => String::new(),
        false => format!("<{p}custShowLst>{}</{p}custShowLst>", written.concat()),
    };
    let mut children = Children::new(tree, root, ORDER);
    children.set(&["custShowLst"], xml);
    children.write(patch);
    Ok(())
}

/// Настройка с показом, который ещё существует.
pub(super) fn settled(deck: &Presentation) -> ShowOptions {
    let own = deck.show_options;
    ShowOptions {
        custom: own.custom.filter(|id| deck.custom_show(*id).is_some()),
        ..own
    }
}

pub(super) fn options(
    parts: &mut Parts<'_>,
    main: &str,
    options: ShowOptions,
) -> Result<(), PptxError> {
    let part = match related(&parts.package, main, "presProps")? {
        Some(part) => part,
        None => {
            let space = ns::SLIDE;
            let body = format!(
                "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<p:presentationPr xmlns:p=\"{space}\"/>"
            );
            let part = parts.add("ppt/presProps", "presentationml.presProps", body)?;
            parts.relate(main, "presProps", &part)?;
            part
        }
    };
    let tree = parts.package.xml(&part)?;
    let root = tree.root();
    let mut patch = Patch::new();
    match tree.child(root, ns::SLIDE, "showPr") {
        Some(node) => change(&tree, node, options, &mut patch),
        None => {
            let p = tree.prefix(root);
            let is_on = |flag: bool| u8::from(flag);
            let (loops, timings) = (is_on(options.loops), is_on(options.uses_timings));
            let voice = is_on(options.plays_voice);
            let slides = match options.custom {
                Some(id) => format!("<{p}custShow id=\"{id}\"/>"),
                None => format!("<{p}sldAll/>"),
            };
            let xml = format!(
                "<{p}showPr loop=\"{loops}\" showNarration=\"{voice}\" useTimings=\"{timings}\"><{p}present/>{slides}</{p}showPr>"
            );
            let mut children = Children::new(&tree, root, PROPERTIES);
            children.set(&["showPr"], xml);
            children.write(&mut patch);
        }
    }
    parts.package.patch(&part, patch)?;
    Ok(())
}

fn change(tree: &XmlTree, node: NodeId, options: ShowOptions, patch: &mut Patch) {
    for (name, wanted, usual) in [
        ("loop", options.loops, false),
        ("useTimings", options.uses_timings, true),
        ("showNarration", options.plays_voice, false),
    ] {
        if crate::read::flag(tree, node, name).unwrap_or(usual) != wanted {
            let value = if wanted { "1" } else { "0" };
            patch.set_attribute(tree, node, name, Some(value));
        }
    }
    let known = tree.child(node, ns::SLIDE, "custShow");
    let current = known.and_then(|known| number(tree, known, "id"));
    if current == options.custom && known.is_some() == options.custom.is_some() {
        return;
    }
    let p = tree.prefix(node);
    let xml = match options.custom {
        Some(id) => format!("<{p}custShow id=\"{id}\"/>"),
        None => format!("<{p}sldAll/>"),
    };
    let mut children = Children::new(tree, node, SETTINGS);
    children.set(&["sldAll", "sldRg", "custShow"], xml);
    children.write(patch);
}
