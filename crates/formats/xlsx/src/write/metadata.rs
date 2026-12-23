//! Описание динамических массивов. Без него Excel показал бы старую формулу
//! массива в фигурных скобках.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};

use super::after;
use crate::read::number;
use crate::{XlsxError, XlsxFile};

const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.sheetMetadata+xml";
const REL: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/sheetMetadata";
const DYNAMIC: &str = "http://schemas.microsoft.com/office/spreadsheetml/2017/dynamicarray";

/// Добавляет описание и возвращает его номер для атрибута `cm`.
pub(super) fn declare(file: &XlsxFile, package: &mut Package) -> Result<u32, XlsxError> {
    if let Some(name) = file.package.related(&file.main, "sheetMetadata")?
        && file.package.contains(&name)
    {
        let tree = file.package.xml(&name)?;
        let (patch, index) = extend(&tree);
        package.patch(&name, patch)?;
        return Ok(index);
    }
    let folder = file.main.rsplit_once('/').map_or("", |(folder, _)| folder);
    let name = if folder.is_empty() {
        "metadata.xml".to_owned()
    } else {
        format!("{folder}/metadata.xml")
    };
    let body = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n\
         <metadata xmlns=\"{}\">{}{}{}</metadata>",
        ns::SHEET,
        list("", "metadataTypes", "", &metadata_type("")),
        future(""),
        list("", "cellMetadata", "", &record("", 1)),
    );
    package.add_part(&name, TYPE, body.into_bytes())?;
    package.add_relationship(&file.main, REL, &name)?;
    Ok(1)
}

fn metadata_type(p: &str) -> String {
    format!(
        "<{p}metadataType name=\"XLDAPR\" minSupportedVersion=\"120000\" copy=\"1\" pasteAll=\"1\" \
         pasteValues=\"1\" merge=\"1\" splitFirst=\"1\" rowColShift=\"1\" clearFormats=\"1\" \
         clearComments=\"1\" assign=\"1\" coerce=\"1\" cellMeta=\"1\"/>"
    )
}

fn future(p: &str) -> String {
    let block = format!(
        "<{p}bk><{p}extLst><{p}ext uri=\"{{bdbb8cdc-fa1e-496e-a857-3c3f30c029c3}}\">\
         <xda:dynamicArrayProperties xmlns:xda=\"{DYNAMIC}\" fDynamic=\"1\" fCollapsed=\"0\"/>\
         </{p}ext></{p}extLst></{p}bk>"
    );
    list(p, "futureMetadata", " name=\"XLDAPR\"", &block)
}

fn record(p: &str, kind: u32) -> String {
    format!("<{p}bk><{p}rc t=\"{kind}\" v=\"0\"/></{p}bk>")
}

fn list(p: &str, name: &str, attributes: &str, item: &str) -> String {
    format!("<{p}{name}{attributes} count=\"1\">{item}</{p}{name}>")
}

/// Дополняет существующую часть, в которой описаны другие метаданные.
fn extend(tree: &XmlTree) -> (Patch, u32) {
    let p = tree.prefix(tree.root());
    let mut patch = Patch::new();
    let types = append(
        tree,
        "metadataTypes",
        &["metadataTypes"],
        &metadata_type(p),
        &mut patch,
    );
    patch.insert(
        after(
            tree,
            &[
                "metadataTypes",
                "metadataStrings",
                "mdxMetadata",
                "futureMetadata",
            ],
        ),
        future(p),
    );
    let before = [
        "metadataTypes",
        "metadataStrings",
        "mdxMetadata",
        "futureMetadata",
    ];
    let index = append(tree, "cellMetadata", &before, &record(p, types), &mut patch);
    (patch, index)
}

/// Добавляет запись в список и возвращает её номер с единицы.
fn append(tree: &XmlTree, name: &str, before: &[&str], item: &str, patch: &mut Patch) -> u32 {
    let p = tree.prefix(tree.root());
    let known: Option<NodeId> = tree.child(tree.root(), ns::SHEET, name);
    match known.and_then(|node| Some((node, tree.inner(node)?))) {
        Some((node, inner)) => {
            let count = number::<u32>(tree, node, "count")
                .unwrap_or_else(|| tree.elements(node).count() as u32);
            patch.set_attribute(tree, node, "count", Some(&(count + 1).to_string()));
            patch.insert(inner.end, item);
            count + 1
        }
        None => {
            patch.insert(after(tree, before), list(p, name, "", item));
            1
        }
    }
}
