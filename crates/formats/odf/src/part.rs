//! Часть документа с привычными именами элементов и атрибутов.

use ro_codecs::xml::{NodeId, NodeKind, XmlTree};
use ro_codecs::{CodecError, Limits};

use crate::names;

#[derive(Debug, Clone)]
pub struct Part {
    tree: XmlTree,
}

impl Part {
    pub fn parse(name: &str, bytes: &[u8], limits: &Limits) -> Result<Self, CodecError> {
        Ok(Self {
            tree: XmlTree::parse(name, bytes, limits)?,
        })
    }

    pub fn root(&self) -> NodeId {
        self.tree.root()
    }

    /// Префикс и имя элемента. У текста и комментариев они пустые.
    pub fn name(&self, node: NodeId) -> (&'static str, &str) {
        match self.tree.kind(node) {
            NodeKind::Element => (
                names::prefix(self.tree.namespace(node)),
                self.tree.local_name(node),
            ),
            _ => ("", ""),
        }
    }

    pub fn is(&self, node: NodeId, name: &str) -> bool {
        let (prefix, local) = self.name(node);
        !prefix.is_empty() && name.split_once(':') == Some((prefix, local))
    }

    pub fn attribute(&self, node: NodeId, name: &str) -> Option<String> {
        let (prefix, local) = name.split_once(':')?;
        let mut all = self.tree.attributes(node).into_iter();
        all.find(|one| one.local == local && names::prefix(one.namespace) == prefix)
            .map(|one| one.value.into_owned())
    }

    /// Целое значение атрибута.
    pub fn number(&self, node: NodeId, name: &str) -> Option<i64> {
        self.attribute(node, name)?.trim().parse().ok()
    }

    pub fn flag(&self, node: NodeId, name: &str) -> bool {
        self.attribute(node, name).as_deref() == Some("true")
    }

    /// Все атрибуты с привычными именами.
    pub fn attributes(&self, node: NodeId) -> impl Iterator<Item = (String, String)> + '_ {
        self.tree.attributes(node).into_iter().map(|one| {
            let prefix = names::prefix(one.namespace);
            (format!("{prefix}:{}", one.local), one.value.into_owned())
        })
    }

    /// Все дети, в том числе куски текста.
    pub fn nodes(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.tree.children(node)
    }

    pub fn elements(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.tree.elements(node)
    }

    pub fn child(&self, node: NodeId, name: &str) -> Option<NodeId> {
        self.elements(node).find(|child| self.is(*child, name))
    }

    pub fn children<'a>(
        &'a self,
        node: NodeId,
        name: &'a str,
    ) -> impl Iterator<Item = NodeId> + 'a {
        self.elements(node)
            .filter(move |child| self.is(*child, name))
    }

    pub fn descendants(&self, node: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.tree.descendants(node)
    }

    /// Кусок текста между элементами. `None` — это не текст.
    pub fn characters(&self, node: NodeId) -> Option<String> {
        match self.tree.kind(node) {
            NodeKind::Text | NodeKind::CData | NodeKind::Reference => Some(self.tree.text(node)),
            NodeKind::Element | NodeKind::Other => None,
        }
    }

    /// Весь текст внутри элемента без разметки.
    pub fn text(&self, node: NodeId) -> String {
        self.tree.text(node)
    }
}
