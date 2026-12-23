//! Стили абзацев, символов и таблиц.

use std::collections::HashMap;

use ro_codecs::xml::NodeId;
use ro_manuscript::{MAX_DEPTH, Manuscript, Style, StyleKind};
use ro_opc::ns;

use super::table::TableStyle;
use super::{Part, Reader};

impl Reader<'_> {
    pub(super) fn styles(&mut self, part: &Part, manuscript: &mut Manuscript) {
        let tree = &part.tree;
        let root = tree.root();
        if let Some(node) = tree.path(root, ns::WORD, &["docDefaults", "rPrDefault", "rPr"]) {
            manuscript.text = self.text_look(part, node);
        }
        if let Some(node) = tree.path(root, ns::WORD, &["docDefaults", "pPrDefault", "pPr"]) {
            manuscript.paragraph = self.paragraph_look(part, node);
        }
        let mut tables = Vec::new();
        let mut autos = HashMap::new();
        for node in tree.children_named(root, ns::WORD, "style") {
            let Some(id) = part.attribute(node, "styleId") else {
                continue;
            };
            let kind = match part.attribute(node, "type").as_deref() {
                Some("character") => StyleKind::Character,
                Some("table") => {
                    tables.push((id, node));
                    continue;
                }
                None | Some("paragraph") => StyleKind::Paragraph,
                Some(_) => continue,
            };
            if let Some(own) = part.child(node, "pPr") {
                autos.insert(id.clone(), super::look::autos(part, own));
            }
            manuscript.styles.push(self.style(part, node, id, kind));
        }
        for (id, node) in &tables {
            // Свойства предков лежат под своими.
            let mut style = TableStyle::default();
            let mut next = Some(*node);
            for _ in 0..MAX_DEPTH {
                let Some(node) = next else {
                    break;
                };
                style = style.over(&self.table_style(part, node));
                let parent = part.value(node, "basedOn");
                next = parent.and_then(|parent| {
                    let known = tables.iter().find(|(id, _)| *id == parent);
                    known.map(|(_, node)| *node)
                });
            }
            self.tables.insert(id.clone(), style);
        }
        for style in &manuscript.styles {
            let mut look = style.paragraph.clone();
            let mut auto = autos.get(&style.id).copied().unwrap_or_default();
            let mut parent = style.parent.as_ref();
            for _ in 0..MAX_DEPTH {
                let known = manuscript.styles.iter().find(|own| Some(&own.id) == parent);
                let Some(known) = known else { break };
                look = look.over(&known.paragraph);
                let base = autos.get(&known.id).copied().unwrap_or_default();
                auto = std::array::from_fn(|side| auto[side].or(base[side]));
                parent = known.parent.as_ref();
            }
            if style.is_default && style.kind == StyleKind::Paragraph {
                self.looks.insert(None, look.clone());
                self.autos.insert(None, auto);
            }
            self.looks.insert(Some(style.id.clone()), look);
            self.autos.insert(Some(style.id.clone()), auto);
        }
    }

    fn style(&self, part: &Part, node: NodeId, id: String, kind: StyleKind) -> Style {
        let default = part.attribute(node, "default");
        let text = part.child(node, "rPr");
        let paragraph = part.child(node, "pPr");
        Style {
            name: part.value(node, "name").unwrap_or_else(|| id.clone()),
            id,
            kind,
            parent: part.value(node, "basedOn"),
            next: part.value(node, "next"),
            text: text
                .map(|node| self.text_look(part, node))
                .unwrap_or_default(),
            paragraph: paragraph
                .map(|node| self.paragraph_look(part, node))
                .unwrap_or_default(),
            is_default: matches!(default.as_deref(), Some("1" | "true" | "on")),
        }
    }
}
