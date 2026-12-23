//! SmartArt: данные, раскладка, стиль, цвета и готовый рисунок в отдельных
//! частях файла.

mod data;
mod read;
mod write;

use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;

pub use read::Store;
pub use write::{Sizes, change, create, outdated};

pub(crate) const DIAGRAM: &str = "http://schemas.openxmlformats.org/drawingml/2006/diagram";
/// Пространство имён готового рисунка.
pub(crate) const PICTURE: &str = "http://schemas.microsoft.com/office/drawing/2008/diagram";
/// Начало имён наших раскладок, стиля и цветов.
pub(crate) const OWN: &str = "urn:rustoffice:diagram:";

const NAMES: [&str; 4] = ["dm", "lo", "qs", "cs"];

/// Отношения четырёх частей: данные, раскладка, стиль и цвета.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Ids(pub [String; 4]);

impl Ids {
    /// Ссылки `relIds` внутри рамки объекта.
    pub fn of(tree: &XmlTree, frame: NodeId) -> Option<Self> {
        let node = Self::node(tree, frame)?;
        let read = |name| {
            let value = tree.attribute_ns(node, ns::REL, name);
            value.unwrap_or_default().into_owned()
        };
        let ids = NAMES.map(read);
        (!ids[0].is_empty()).then_some(Self(ids))
    }

    fn node(tree: &XmlTree, frame: NodeId) -> Option<NodeId> {
        let mut all = tree.descendants(frame);
        all.find(|node| tree.local_name(*node) == "relIds" && tree.namespace(*node) == DIAGRAM)
    }

    /// Направляет прежние ссылки на другие части.
    pub fn replace(
        &self,
        tree: &XmlTree,
        frame: NodeId,
        patch: &mut ro_codecs::Patch,
    ) -> Option<()> {
        let node = Self::node(tree, frame)?;
        for own in tree.attributes(node) {
            let place = NAMES.iter().position(|name| *name == own.local);
            let Some(place) = place.filter(|_| own.namespace == ns::REL) else {
                continue;
            };
            if own.value != self.0[place] {
                patch.replace(
                    own.value_range,
                    escape_attribute(&self.0[place]).to_string(),
                );
            }
        }
        Some(())
    }

    /// Содержимое `a:graphic` с объявленными пространствами имён.
    pub fn graphic_xml(&self) -> String {
        let links = NAMES.iter().zip(&self.0);
        let links: String = links
            .map(|(name, id)| format!(" r:{name}=\"{}\"", escape_attribute(id)))
            .collect();
        format!(
            "<a:graphic xmlns:a=\"{}\"><a:graphicData uri=\"{DIAGRAM}\">\
             <dgm:relIds xmlns:dgm=\"{DIAGRAM}\" xmlns:r=\"{}\"{links}/></a:graphicData></a:graphic>",
            ns::DRAWING,
            ns::REL
        )
    }
}

#[cfg(test)]
mod tests;
