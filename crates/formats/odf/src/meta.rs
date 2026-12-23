//! Свойства файла.

use ro_codecs::xml::{escape_attribute, escape_text};
use ro_properties::{Properties, Property};

use crate::OdfFile;

const PLACES: [(&str, Property); 6] = [
    ("dc:title", Property::Title),
    ("dc:subject", Property::Subject),
    ("meta:initial-creator", Property::Author),
    ("dc:creator", Property::LastAuthor),
    ("dc:description", Property::Description),
    ("meta:keyword", Property::Keywords),
];

/// Свойство, добавленное человеком или системой документооборота.
const CUSTOM: &str = "meta:user-defined";

impl OdfFile {
    pub fn properties(&self) -> Properties {
        let mut output = Properties::default();
        let Some(part) = &self.meta else {
            return output;
        };
        let Some(meta) = part.child(part.root(), "office:meta") else {
            return output;
        };
        for (name, property) in PLACES {
            // Каждое ключевое слово лежит в своём элементе.
            let values = part.children(meta, name).map(|node| part.text(node));
            let value = values.collect::<Vec<_>>().join(", ");
            output.set(property, value.trim());
        }
        if output.get(Property::Author).is_empty() {
            let author = output.get(Property::LastAuthor).to_owned();
            output.set(Property::Author, &author);
        }
        for node in part.children(meta, CUSTOM) {
            let name = part.attribute(node, "meta:name").unwrap_or_default();
            output.add_custom(&name, &part.text(node));
        }
        output
    }
}

/// Часть `meta.xml` без времени и названия компьютера.
pub(crate) fn write(properties: &Properties) -> String {
    let mut output = String::from("<office:meta><meta:generator>RustOffice</meta:generator>");
    for (name, property) in PLACES {
        let value = properties.get(property);
        if !value.is_empty() {
            output += &format!("<{name}>{}</{name}>", escape_text(value));
        }
    }
    for (name, value) in &properties.custom {
        output += &format!(
            "<{CUSTOM} meta:name=\"{}\" meta:value-type=\"string\">{}</{CUSTOM}>",
            escape_attribute(name),
            escape_text(value)
        );
    }
    output + "</office:meta>"
}
