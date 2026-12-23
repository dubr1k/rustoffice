//! Свойства файла Office. Они лежат в трёх частях пакета: основные, свойства
//! программы и добавленные пользователем. Одинаково устроены в DOCX, XLSX и
//! PPTX.

mod people;
mod places;
mod write;

use ro_codecs::xml::XmlTree;
use ro_opc::{OpcError, Package};
use ro_properties::Properties;

use places::{APP, CORE, CREATED, CUSTOM, MODIFIED, TECHNICAL, TEXTS, THUMBNAIL};

pub use write::write;

/// Свойства файла. Повреждённая часть не мешает открыть документ: её сведения
/// просто не показываются.
pub fn read(package: &Package) -> Properties {
    let mut output = Properties::default();
    let trees = [CORE, APP].map(|part| (part, tree(package, part)));
    let text = |part: &str, namespace: &str, name: &str| {
        let (_, tree) = trees.iter().find(|(known, _)| *known == part)?;
        let tree = tree.as_ref()?;
        let node = tree.child(tree.root(), namespace, name)?;
        let text = tree.text(node).trim().to_owned();
        (!text.is_empty()).then_some(text)
    };
    for (property, place) in TEXTS {
        if let Some(value) = text(place.part, place.namespace, place.name) {
            output.set(property, &value);
        }
    }
    let date = |place: places::Place| text(place.part, place.namespace, place.name);
    output.created = date(CREATED).unwrap_or_default();
    output.modified = date(MODIFIED).unwrap_or_default();
    for place in TECHNICAL {
        if let Some(value) = text(place.part, place.namespace, place.name) {
            output.technical.push((place.name.to_owned(), value));
        }
    }
    if let Some(tree) = tree(package, CUSTOM) {
        for node in tree.elements(tree.root()) {
            if let Some(name) = tree.attribute(node, "name") {
                let value = tree.text(node).trim().to_owned();
                output.custom.push((name.into_owned(), value));
            }
        }
    }
    output.has_thumbnail = matches!(part(package, THUMBNAIL), Ok(Some(_)));
    output
}

fn part(package: &Package, kind: &str) -> Result<Option<String>, OpcError> {
    let name = package.related("", kind)?;
    Ok(name.filter(|name| package.contains(name)))
}

fn tree(package: &Package, kind: &str) -> Option<XmlTree> {
    let name = part(package, kind).ok()??;
    package.xml(&name).ok()
}
