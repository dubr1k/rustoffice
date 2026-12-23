use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::{List, ListLevel, NumberStyle, Numbering};

use super::properties::length;
use super::{attribute, child_value};

#[derive(Default)]
pub(crate) struct Definitions {
    pub numbering: Numbering,
    /// Уровни, закреплённые за стилями: определение, стиль, уровень.
    linked: Vec<(String, String, u8)>,
}

impl Definitions {
    pub fn level_of_style(&self, list: &str, style: &str) -> u8 {
        let definition = self.numbering.lists.get(list).map(|list| &list.definition);
        self.linked
            .iter()
            .find(|(owner, linked, _)| Some(owner) == definition && linked == style)
            .map_or(0, |(_, _, level)| *level)
    }
}

pub(crate) fn read(tree: &XmlTree) -> Definitions {
    let root = tree.root();
    let mut linked = Vec::new();
    let mut definitions: HashMap<String, Vec<ListLevel>> = HashMap::new();
    for node in tree.children_named(root, ns::WORD, "abstractNum") {
        let Some(id) = attribute(tree, node, "abstractNumId") else {
            continue;
        };
        let levels = tree.children_named(node, ns::WORD, "lvl").take(9);
        let mut output = Vec::new();
        for (at, level) in levels.enumerate() {
            if let Some(style) = child_value(tree, level, "pStyle") {
                linked.push((id.clone(), style, at as u8));
            }
            output.push(read_level(tree, level));
        }
        definitions.insert(id, output);
    }
    let mut numbering = Numbering {
        definitions: definitions.keys().cloned().collect(),
        ..Numbering::default()
    };
    for node in tree.children_named(root, ns::WORD, "num") {
        let Some(id) = attribute(tree, node, "numId") else {
            continue;
        };
        let Some(definition) = child_value(tree, node, "abstractNumId") else {
            continue;
        };
        let mut levels = definitions.get(&definition).cloned().unwrap_or_default();
        let mut restarts = Vec::new();
        for change in tree.children_named(node, ns::WORD, "lvlOverride") {
            let Some(level) = attribute(tree, change, "ilvl").and_then(|v| v.parse::<u8>().ok())
            else {
                continue;
            };
            if let Some(own) = tree.child(change, ns::WORD, "lvl")
                && let Some(slot) = levels.get_mut(usize::from(level))
            {
                *slot = read_level(tree, own);
            }
            if let Some(start) =
                child_value(tree, change, "startOverride").and_then(|v| v.parse().ok())
            {
                restarts.push((level, start));
            }
        }
        let list = List {
            linked: linked
                .iter()
                .filter(|(owner, ..)| *owner == definition)
                .map(|(_, style, level)| (*level, style.clone()))
                .collect(),
            definition,
            levels,
            restarts,
        };
        numbering.lists.insert(id, list);
    }
    Definitions { numbering, linked }
}

fn read_level(tree: &XmlTree, node: NodeId) -> ListLevel {
    let style = match child_value(tree, node, "numFmt").as_deref() {
        Some("bullet") => NumberStyle::Bullet,
        Some("none") => NumberStyle::None,
        Some("decimalZero") => NumberStyle::DecimalZero,
        Some("lowerLetter") => NumberStyle::LowerLetter,
        Some("upperLetter") => NumberStyle::UpperLetter,
        Some("lowerRoman") => NumberStyle::LowerRoman,
        Some("upperRoman") => NumberStyle::UpperRoman,
        Some("russianLower") => NumberStyle::RussianLower,
        Some("russianUpper") => NumberStyle::RussianUpper,
        _ => NumberStyle::Decimal,
    };
    let indent = tree.path(node, ns::WORD, &["pPr", "ind"]);
    let of = |name| indent.and_then(|node| length(tree, node, name));
    ListLevel {
        start: child_value(tree, node, "start")
            .and_then(|value| value.parse().ok())
            .unwrap_or(1),
        style,
        pattern: child_value(tree, node, "lvlText").unwrap_or_default(),
        indent_start: of("start").or_else(|| of("left")),
        indent_first: of("hanging")
            .map(|value| -value)
            .or_else(|| of("firstLine")),
    }
}
