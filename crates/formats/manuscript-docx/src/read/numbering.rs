//! Списки.

use std::collections::HashMap;

use ro_codecs::xml::NodeId;
use ro_manuscript::{Level, List, Manuscript, Marker};
use ro_opc::ns;

use super::{Part, Reader};

impl Reader<'_> {
    pub(super) fn numbering(&mut self, part: &Part, manuscript: &mut Manuscript) {
        let tree = &part.tree;
        let mut kinds: HashMap<String, List> = HashMap::new();
        for node in tree.children_named(tree.root(), ns::WORD, "abstractNum") {
            if let Some(id) = part.attribute(node, "abstractNumId") {
                kinds.insert(id, self.levels(part, node));
            }
        }
        for node in tree.children_named(tree.root(), ns::WORD, "num") {
            let Some(id) = part.attribute(node, "numId") else {
                continue;
            };
            let kind = part.value(node, "abstractNumId");
            let kind = kind.and_then(|kind| kinds.get(&kind)).cloned();
            let mut list = kind.unwrap_or_default();
            for change in tree.children_named(node, ns::WORD, "lvlOverride") {
                let place = part.number::<usize>(change, "ilvl").unwrap_or_default();
                let Some(level) = list.levels.get_mut(place) else {
                    continue;
                };
                if let Some(own) = part.child(change, "lvl") {
                    *level = self.level(part, own);
                }
                let start = part.value(change, "startOverride");
                if let Some(start) = start.and_then(|start| start.parse().ok()) {
                    level.start = start;
                }
            }
            self.lists.insert(id, manuscript.lists.len());
            manuscript.lists.push(list);
        }
    }

    fn levels(&self, part: &Part, node: NodeId) -> List {
        let levels = part.tree.children_named(node, ns::WORD, "lvl");
        List {
            levels: levels
                .take(usize::from(List::LEVELS))
                .map(|node| self.level(part, node))
                .collect(),
        }
    }

    fn level(&self, part: &Part, node: NodeId) -> Level {
        let marker = match part.value(node, "numFmt").as_deref() {
            Some("bullet") => Marker::Bullet,
            Some("none") => Marker::None,
            Some("decimalZero") => Marker::PaddedDecimal,
            Some("lowerLetter") => Marker::LowerLetter,
            Some("upperLetter") => Marker::UpperLetter,
            Some("lowerRoman") => Marker::LowerRoman,
            Some("upperRoman") => Marker::UpperRoman,
            Some("russianLower") => Marker::RussianLower,
            Some("russianUpper") => Marker::RussianUpper,
            _ => Marker::Decimal,
        };
        let look = part.child(node, "pPr");
        let look = look.map(|node| self.paragraph_look(part, node));
        let look = look.unwrap_or_default();
        let text = part.child(node, "rPr");
        Level {
            marker,
            text: part.value(node, "lvlText").unwrap_or_default(),
            start: part
                .value(node, "start")
                .and_then(|start| start.parse().ok())
                .unwrap_or(1),
            start_indent: look.start.unwrap_or_default(),
            first_indent: look.first.unwrap_or_default(),
            look: text
                .map(|node| self.text_look(part, node))
                .unwrap_or_default(),
        }
    }
}
