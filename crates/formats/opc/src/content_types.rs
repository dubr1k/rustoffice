use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_attribute};

use crate::{OpcError, ns};

pub(crate) struct ContentTypes {
    defaults: Vec<(String, String)>,
    overrides: Vec<(String, String)>,
}

impl ContentTypes {
    pub fn read(tree: &XmlTree) -> Result<Self, OpcError> {
        let mut types = Self {
            defaults: Vec::new(),
            overrides: Vec::new(),
        };
        for node in tree.elements(tree.root()) {
            let value = |name: &str| tree.attribute(node, name).unwrap_or_default().into_owned();
            if tree.is(node, ns::CONTENT_TYPES, "Default") {
                types
                    .defaults
                    .push((value("Extension"), value("ContentType")));
            } else if tree.is(node, ns::CONTENT_TYPES, "Override") {
                let name = value("PartName").trim_start_matches('/').to_owned();
                types.overrides.push((name, value("ContentType")));
            }
        }
        Ok(types)
    }

    pub fn of(&self, name: &str) -> Option<String> {
        let exact = self
            .overrides
            .iter()
            .find(|(part, _)| part.eq_ignore_ascii_case(name));
        let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
        exact
            .or_else(|| {
                self.defaults
                    .iter()
                    .find(|(known, _)| known.eq_ignore_ascii_case(extension))
            })
            .map(|(_, content_type)| content_type.clone())
    }

    pub fn declare(&self, tree: &XmlTree, name: &str, content_type: &str) -> Patch {
        let mut patch = Patch::new();
        if self.of(name).as_deref() != Some(content_type) {
            let element = format!(
                "<{}Override PartName=\"/{}\" ContentType=\"{}\"/>",
                tree.prefix(tree.root()),
                escape_attribute(name),
                escape_attribute(content_type)
            );
            append_child(tree, &mut patch, &element);
        }
        patch
    }

    /// Объявляет тип для расширения, если его ещё нет.
    pub fn declare_media(&self, tree: &XmlTree, name: &str, content_type: &str) -> Patch {
        let extension = name.rsplit_once('.').map_or("", |(_, extension)| extension);
        let mut defaults = self.defaults.iter();
        let known = defaults.find(|(known, _)| known.eq_ignore_ascii_case(extension));
        if known.is_some() || extension.is_empty() {
            return self.declare(tree, name, content_type);
        }
        let mut patch = Patch::new();
        let element = format!(
            "<{}Default Extension=\"{}\" ContentType=\"{}\"/>",
            tree.prefix(tree.root()),
            escape_attribute(extension),
            escape_attribute(content_type)
        );
        // Объявления расширений стоят перед объявлениями частей.
        match tree.elements(tree.root()).next() {
            Some(first) => patch.insert(tree.span(first).start, element),
            None => append_child(tree, &mut patch, &element),
        }
        patch
    }

    pub fn forget(tree: &XmlTree, name: &str) -> Patch {
        let mut patch = Patch::new();
        for node in tree.children_named(tree.root(), ns::CONTENT_TYPES, "Override") {
            let part = tree.attribute(node, "PartName").unwrap_or_default();
            if part.trim_start_matches('/').eq_ignore_ascii_case(name) {
                patch.delete(tree.span(node));
            }
        }
        patch
    }
}

/// Добавляет элемент последним потомком корня, раскрывая пустой тег.
pub(crate) fn append_child(tree: &XmlTree, patch: &mut Patch, element: &str) {
    let root = tree.root();
    match tree.inner(root) {
        Some(inner) => patch.insert(inner.end, element),
        None => {
            let tag = tree.open_tag(root);
            let name = tree.qualified_name(root);
            patch.replace(tag.end - 2..tag.end, format!(">{element}</{name}>"));
        }
    }
}
