//! Модель данных RustOffice и загрузки запросов. Хранятся в отдельной части
//! `customXml`: Excel её не читает, но сохраняет вместе с книгой.

use ro_codecs::xml::{XmlTree, escape_text};
use ro_model::Model;
use ro_opc::{Package, ns};
use ro_sheets::{DataSources, QueryLoad};
use serde::{Deserialize, Serialize};

use crate::XlsxError;

const SPACE: &str = "urn:rustoffice:sheets:analysis:1";
const ITEM: &str = "{0E6C2D5B-96C4-4B0E-8B0B-3C1F4E7A9D21}";

#[derive(Debug, Default, Serialize, Deserialize)]
struct Stored {
    #[serde(default)]
    model: Model,
    #[serde(default)]
    loads: Vec<QueryLoad>,
}

fn part(package: &Package, main: &str) -> Result<Option<(String, String)>, XlsxError> {
    let relationships = package.relationships(main)?;
    let items = relationships.iter().filter(|own| own.is_kind("customXml"));
    for item in items.filter(|own| !own.is_external()) {
        let Ok(bytes) = package.part(&item.target) else {
            continue;
        };
        if !bytes
            .windows(SPACE.len())
            .any(|own| own == SPACE.as_bytes())
        {
            continue;
        }
        let Ok(tree) = XmlTree::parse(&item.target, bytes, package.limits()) else {
            continue;
        };
        if tree.is(tree.root(), SPACE, "analysis") {
            return Ok(Some((item.target.clone(), tree.text(tree.root()))));
        }
    }
    Ok(None)
}

/// Повреждённое описание не мешает открыть книгу.
pub(super) fn read(package: &Package, main: &str) -> Result<(Model, Vec<QueryLoad>), XlsxError> {
    let stored: Stored = part(package, main)?
        .and_then(|(_, text)| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    Ok((stored.model, stored.loads))
}

pub(crate) fn write(
    package: &mut Package,
    main: &str,
    sources: &DataSources,
) -> Result<(), XlsxError> {
    let (model, loads) = read(package, main)?;
    if model == sources.definition && loads == sources.loads {
        return Ok(());
    }
    let stored = Stored {
        model: sources.definition.clone(),
        loads: sources.loads.clone(),
    };
    let json = serde_json::to_string(&stored).unwrap_or_default();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <analysis xmlns=\"{SPACE}\">{}</analysis>",
        escape_text(&json)
    );
    if let Some((name, _)) = part(package, main)? {
        package.replace(&name, xml.into_bytes())?;
        return Ok(());
    }
    let name = package.free_name("customXml/item", "xml");
    package.add_part(&name, "application/xml", xml.into_bytes())?;
    package.add_relationship(main, &format!("{}/customXml", ns::REL), &name)?;
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"no\"?>\n\
         <ds:datastoreItem ds:itemID=\"{ITEM}\" \
         xmlns:ds=\"http://schemas.openxmlformats.org/officeDocument/2006/customXml\">\
         <ds:schemaRefs><ds:schemaRef ds:uri=\"{SPACE}\"/></ds:schemaRefs></ds:datastoreItem>"
    );
    let properties = package.free_name("customXml/itemProps", "xml");
    package.add_part(
        &properties,
        "application/vnd.openxmlformats-officedocument.customXmlProperties+xml",
        xml.into_bytes(),
    )?;
    package.add_relationship(&name, &format!("{}/customXmlProps", ns::REL), &properties)?;
    Ok(())
}
