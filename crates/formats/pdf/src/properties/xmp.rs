//! Пакет XMP: одно и то же значение бывает атрибутом или элементом описания.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
pub const DUBLIN: &str = "http://purl.org/dc/elements/1.1/";
pub const PDF: &str = "http://ns.adobe.com/pdf/1.3/";
pub const XMP: &str = "http://ns.adobe.com/xap/1.0/";
/// Номера и история документа.
pub const MEDIA: &str = "http://ns.adobe.com/xap/1.0/mm/";

/// Как записано значение.
#[derive(Clone, Copy)]
pub enum Form {
    Text,
    /// Список людей.
    List,
    /// Одно значение на разных языках.
    Languages,
}

/// Пространство имён, имя и запись значения.
#[derive(Clone, Copy)]
pub struct Place(pub &'static str, pub &'static str, pub Form);

fn list(tree: &XmlTree) -> Option<NodeId> {
    let root = tree.root();
    match tree.is(root, RDF, "RDF") {
        true => Some(root),
        false => tree.child(root, RDF, "RDF"),
    }
}

fn descriptions(tree: &XmlTree) -> impl Iterator<Item = NodeId> + '_ {
    let list = list(tree).into_iter();
    list.flat_map(|list| tree.children_named(list, RDF, "Description"))
}

pub fn get(tree: &XmlTree, Place(namespace, name, _): Place) -> Option<String> {
    let value = descriptions(tree).find_map(|node| {
        if let Some(value) = tree.attribute_ns(node, namespace, name) {
            return Some(value.into_owned());
        }
        let own = tree.child(node, namespace, name)?;
        let items = tree.descendants_named(own, RDF, "li");
        let items: Vec<String> = items
            .map(|item| tree.text(item).trim().to_owned())
            .collect();
        Some(match items.is_empty() {
            true => tree.text(own),
            false => items.join("; "),
        })
    })?;
    let value = value.trim();
    (!value.is_empty()).then(|| value.to_owned())
}

/// Есть ли в описании что-нибудь из пространства имён.
pub fn has(tree: &XmlTree, namespace: &str) -> bool {
    descriptions(tree).any(|node| {
        let mut attributes = tree.attributes(node).into_iter();
        attributes.any(|own| own.namespace == namespace)
            || tree
                .elements(node)
                .any(|own| tree.namespace(own) == namespace)
    })
}

/// Убирает значения, для которых `is_gone` вернул истину, и добавляет новые.
/// Остальное содержимое пакета, например отметка PDF/A, не меняется.
pub fn change(
    tree: &XmlTree,
    is_gone: impl Fn(&str, &str) -> bool,
    added: &[(Place, &str)],
) -> Option<String> {
    let mut patch = Patch::new();
    for node in descriptions(tree) {
        for own in tree.attributes(node) {
            if is_gone(own.namespace, own.local) {
                patch.delete(own.full_range);
            }
        }
        for own in tree.elements(node) {
            if is_gone(tree.namespace(own), tree.local_name(own)) {
                patch.delete(tree.span(own));
            }
        }
    }
    if !added.is_empty() {
        let values: String = added
            .iter()
            .map(|(place, value)| element(*place, value))
            .collect();
        let text =
            format!("<r:Description xmlns:r=\"{RDF}\" r:about=\"\">{values}</r:Description>");
        patch.insert(tree.inner(list(tree)?)?.end, text);
    }
    patch.apply(tree.source()).ok()
}

fn element(Place(namespace, name, form): Place, value: &str) -> String {
    let value = escape_text(value);
    let value = match form {
        Form::Text => value,
        Form::List => format!("<r:Seq><r:li>{value}</r:li></r:Seq>"),
        Form::Languages => {
            format!("<r:Alt><r:li xml:lang=\"x-default\">{value}</r:li></r:Alt>")
        }
    };
    format!("<v:{name} xmlns:v=\"{namespace}\">{value}</v:{name}>")
}

#[cfg(test)]
mod tests {
    use ro_codecs::Limits;

    use super::*;

    #[test]
    fn values_change_and_the_rest_stays() {
        let text = format!(
            "<x:xmpmeta xmlns:x=\"adobe:ns:meta/\"><q:RDF xmlns:q=\"{RDF}\">\
             <q:Description q:about=\"\" xmlns:p=\"{PDF}\" xmlns:d=\"{DUBLIN}\" \
             xmlns:a=\"http://www.aiim.org/pdfa/ns/id/\" p:Producer=\"Old\" a:part=\"2\">\
             <d:creator><q:Seq><q:li>Анна</q:li><q:li>Пётр</q:li></q:Seq></d:creator>\
             </q:Description></q:RDF></x:xmpmeta>"
        );
        let parse =
            |text: &str| XmlTree::parse("XMP", text.as_bytes(), &Limits::default()).unwrap();
        let tree = parse(&text);
        let author = Place(DUBLIN, "creator", Form::List);
        let producer = Place(PDF, "Producer", Form::Text);
        assert_eq!(get(&tree, author).unwrap(), "Анна; Пётр");
        assert_eq!(get(&tree, producer).unwrap(), "Old");
        let is_gone = |_: &str, name: &str| matches!(name, "creator" | "Producer");
        let tree = parse(&change(&tree, is_gone, &[(author, "Ольга")]).unwrap());
        assert_eq!(get(&tree, author).unwrap(), "Ольга");
        assert_eq!(get(&tree, producer), None);
        assert!(tree.source().contains("a:part=\"2\"") && !tree.source().contains("Пётр"));
    }
}
