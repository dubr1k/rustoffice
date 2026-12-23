//! Гиперссылки участков текста и фигур.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Relationship, ns};
use ro_slides::{Link, SlideId};

/// Отношения части и номера слайдов по их частям.
#[derive(Clone, Copy)]
pub(crate) struct Links<'a> {
    pub relationships: &'a [Relationship],
    pub slides: Option<&'a HashMap<String, SlideId>>,
}

impl Links<'_> {
    /// Ссылки, цели которых неизвестны.
    pub const NONE: Links<'static> = Links {
        relationships: &[],
        slides: None,
    };

    /// Ссылка из `hlinkClick` внутри `rPr` или `cNvPr`.
    pub fn read(&self, tree: &XmlTree, owner: NodeId) -> Option<Link> {
        let node = tree.child(owner, ns::DRAWING, "hlinkClick")?;
        let action = tree.attribute(node, "action").unwrap_or_default();
        if action.starts_with("ppaction://media") {
            return None;
        }
        let jump = action.split("jump=").nth(1);
        if action.starts_with("ppaction://hlinkshowjump") {
            return Some(match jump {
                Some("nextslide") => Link::Next,
                Some("previousslide") => Link::Previous,
                Some("firstslide") => Link::First,
                Some("lastslide") => Link::Last,
                Some("endshow") => Link::End,
                _ => Link::Blocked,
            });
        }
        if let Some(query) = action.strip_prefix("ppaction://customshow?") {
            return Some(custom_show(query));
        }
        let id = tree.attribute_ns(node, ns::REL, "id").unwrap_or_default();
        let known = self.relationships.iter().find(|known| known.id == id);
        Some(match (action.as_ref(), known) {
            ("", Some(known)) if known.is_external() => Link::Address(known.target.clone()),
            ("ppaction://hlinksldjump", Some(known)) => {
                let slides = self.slides.and_then(|all| all.get(&known.target));
                slides.map_or(Link::Blocked, |slide| Link::Slide(*slide))
            }
            _ => Link::Blocked,
        })
    }
}

/// Переход `id=0&return=true` к произвольному показу.
fn custom_show(query: &str) -> Link {
    let value = |name: &str| {
        let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
        pairs
            .find(|(known, _)| *known == name)
            .map(|(_, value)| value)
    };
    let id = value("id").and_then(|id| id.parse().ok());
    id.map_or(Link::Blocked, |id| {
        Link::Show(id, value("return") == Some("true"))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn custom_show_is_addressed_by_its_number() {
        assert_eq!(custom_show("id=3&return=true"), Link::Show(3, true));
        assert_eq!(custom_show("id=0"), Link::Show(0, false));
        assert_eq!(custom_show("return=true"), Link::Blocked);
    }
}
