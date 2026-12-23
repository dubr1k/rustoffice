//! Точечная запись свойств: остальное содержимое частей не меняется.

use ro_codecs::Patch;
use ro_codecs::xml::{XmlTree, escape_attribute, escape_text};
use ro_opc::{OpcError, Package, ns};
use ro_properties::{Properties, Property};

use crate::places::{
    APP, APP_XML, CORE, CORE_XML, CREATED, CUSTOM, MODIFIED, Place, TECHNICAL, TEXTS, THUMBNAIL,
};
use crate::{part, read};

const HEADER: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";
const CORE_TYPE: &str = "application/vnd.openxmlformats-package.core-properties+xml";
const APP_TYPE: &str = "application/vnd.openxmlformats-officedocument.extended-properties+xml";
const CUSTOM_TYPE: &str = "application/vnd.openxmlformats-officedocument.custom-properties+xml";
const CUSTOM_XML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/custom-properties";
const TYPES_XML: &str = "http://schemas.openxmlformats.org/officeDocument/2006/docPropsVTypes";
/// Набор свойств, добавленных пользователем.
const CUSTOM_SET: &str = "{D5CDD505-2E9C-101B-9397-08002B2CF9AE}";
const CORE_REL: &str =
    "http://schemas.openxmlformats.org/package/2006/relationships/metadata/core-properties";

/// Переносит свойства в пакет. Без изменений пакет остаётся прежним.
pub fn write(package: &mut Package, properties: &Properties) -> Result<(), OpcError> {
    let before = read(package);
    if before == *properties {
        return Ok(());
    }
    let mut changes: Vec<(Place, String)> = Vec::new();
    for (property, place) in TEXTS {
        let value = properties.get(property);
        if value != before.get(property) {
            changes.push((place, value.to_owned()));
        }
    }
    for (place, value, old) in [
        (CREATED, &properties.created, &before.created),
        (MODIFIED, &properties.modified, &before.modified),
    ] {
        if value != old {
            changes.push((place, value.clone()));
        }
    }
    for place in TECHNICAL {
        let own = |all: &[(String, String)]| all.iter().any(|(name, _)| name == place.name);
        if own(&before.technical) && !own(&properties.technical) {
            changes.push((place, String::new()));
        }
    }
    for kind in [CORE, APP] {
        let own = changes.iter().filter(|(place, _)| place.part == kind);
        let own: Vec<_> = own.collect();
        if !own.is_empty() {
            change(package, kind, &own)?;
        }
    }
    if before.custom != properties.custom {
        change_custom(package, properties)?;
    }
    if before.has_thumbnail
        && !properties.has_thumbnail
        && let Some(name) = part(package, THUMBNAIL)?
    {
        package.remove_part("", &name)?;
    }
    let title = before.get(Property::Title);
    if !title.is_empty() && properties.get(Property::Title) != title || properties.is_empty() {
        forget_titles(package)?;
    }
    if properties.is_empty() {
        crate::people::forget(package)?;
    }
    Ok(())
}

/// Убирает оглавление частей: Word повторяет в нём название документа и
/// заголовки. Office составит его заново.
fn forget_titles(package: &mut Package) -> Result<(), OpcError> {
    let Some(name) = part(package, APP)? else {
        return Ok(());
    };
    let tree = package.xml(&name)?;
    let mut patch = Patch::new();
    for node in tree.elements(tree.root()) {
        if matches!(
            tree.local_name(node),
            "TitlesOfParts" | "HeadingPairs" | "HLinks"
        ) {
            patch.delete(tree.span(node));
        }
    }
    match patch.is_empty() {
        true => Ok(()),
        false => package.patch(&name, patch),
    }
}

fn change(package: &mut Package, kind: &str, own: &[&(Place, String)]) -> Result<(), OpcError> {
    let name = match part(package, kind)? {
        Some(name) => name,
        // Убирать не из чего.
        None if own.iter().all(|(_, value)| value.is_empty()) => return Ok(()),
        None => create(package, kind)?,
    };
    let tree = package.xml(&name)?;
    let root = tree.root();
    let mut patch = Patch::new();
    let mut added = String::new();
    for (place, value) in own {
        let known: Vec<_> = tree
            .children_named(root, place.namespace, place.name)
            .collect();
        for (index, node) in known.iter().enumerate() {
            match tree.inner(*node) {
                Some(inner) if index == 0 && !value.is_empty() => {
                    patch.replace(inner, escape_text(value));
                }
                _ => patch.delete(tree.span(*node)),
            }
        }
        let is_placed = known
            .first()
            .is_some_and(|node| tree.inner(*node).is_some());
        if !value.is_empty() && !is_placed {
            added += &element(&tree, *place, value);
        }
    }
    insert(&tree, &mut patch, added);
    package.patch(&name, patch)
}

fn element(tree: &XmlTree, place: Place, value: &str) -> String {
    const XSI: &str = "http://www.w3.org/2001/XMLSchema-instance";
    let (name, value) = (place.name, escape_text(value));
    let known = tree.prefix_for(tree.root(), place.namespace);
    let (prefix, declared) = match known {
        Some(prefix) => (prefix, String::new()),
        None => (
            "own:".to_owned(),
            format!(" xmlns:own=\"{}\"", place.namespace),
        ),
    };
    let kind = match name {
        "created" | "modified" => {
            // Тип даты записан именем с префиксом, поэтому он объявляется тут же.
            let terms = place.namespace;
            format!(" xmlns:xsi=\"{XSI}\" xmlns:dcterms=\"{terms}\" xsi:type=\"dcterms:W3CDTF\"")
        }
        _ => String::new(),
    };
    format!("<{prefix}{name}{declared}{kind}>{value}</{prefix}{name}>")
}

/// Заводит пустую часть и связывает её с пакетом.
fn create(package: &mut Package, kind: &str) -> Result<String, OpcError> {
    let (stem, content_type, relation, body) = match kind {
        CORE => (
            "docProps/core",
            CORE_TYPE,
            CORE_REL.to_owned(),
            format!(
                "<cp:coreProperties xmlns:cp=\"{CORE_XML}\" \
                 xmlns:dc=\"http://purl.org/dc/elements/1.1/\" \
                 xmlns:dcterms=\"http://purl.org/dc/terms/\"></cp:coreProperties>"
            ),
        ),
        CUSTOM => (
            "docProps/custom",
            CUSTOM_TYPE,
            format!("{}/{CUSTOM}", ns::REL),
            format!("<Properties xmlns=\"{CUSTOM_XML}\"></Properties>"),
        ),
        _ => (
            "docProps/app",
            APP_TYPE,
            format!("{}/{APP}", ns::REL),
            format!("<Properties xmlns=\"{APP_XML}\"></Properties>"),
        ),
    };
    let mut name = format!("{stem}.xml");
    let mut number = 1;
    while package
        .part_names()
        .any(|known| known.eq_ignore_ascii_case(&name))
    {
        number += 1;
        name = format!("{stem}{number}.xml");
    }
    package.add_part(
        &name,
        content_type,
        (HEADER.to_owned() + &body).into_bytes(),
    )?;
    package.add_relationship("", &relation, &name)?;
    Ok(name)
}

/// Переносит добавленные свойства. Те, что не менялись, остаются как были: у
/// них бывает свой вид значения.
fn change_custom(package: &mut Package, properties: &Properties) -> Result<(), OpcError> {
    let name = match part(package, CUSTOM)? {
        Some(name) if properties.custom.is_empty() => return package.remove_part("", &name),
        Some(name) => name,
        None if properties.custom.is_empty() => return Ok(()),
        None => create(package, CUSTOM)?,
    };
    let tree = package.xml(&name)?;
    let root = tree.root();
    let mut patch = Patch::new();
    let mut wanted: Vec<_> = properties.custom.iter().collect();
    // Первые два номера заняты, остальные не повторяются.
    let numbers = tree.elements(root).filter_map(|node| {
        let number = tree.attribute(node, "pid")?;
        number.parse::<u32>().ok()
    });
    let mut number = numbers.max().unwrap_or(1).max(1);
    let mut property = |(name, value): &(String, String)| {
        number = number.saturating_add(1);
        format!(
            "<property xmlns=\"{CUSTOM_XML}\" fmtid=\"{CUSTOM_SET}\" pid=\"{number}\" \
             name=\"{}\"><vt:lpwstr xmlns:vt=\"{TYPES_XML}\">{}</vt:lpwstr></property>",
            escape_attribute(name),
            escape_text(value)
        )
    };
    for node in tree.elements(root) {
        let own = tree.attribute(node, "name");
        let place = wanted
            .iter()
            .position(|(known, _)| own.as_ref().is_some_and(|own| known == own));
        match place.map(|place| wanted.remove(place)) {
            Some(own) if own.1 == tree.text(node).trim() => {}
            Some(own) => patch.replace(tree.span(node), property(own)),
            None => patch.delete(tree.span(node)),
        }
    }
    let added: String = wanted.into_iter().map(property).collect();
    insert(&tree, &mut patch, added);
    package.patch(&name, patch)
}

/// Ставит новые элементы в конец корня.
fn insert(tree: &XmlTree, patch: &mut Patch, added: String) {
    let root = tree.root();
    match (tree.inner(root), added.is_empty()) {
        (_, true) => {}
        (Some(inner), false) => patch.insert(inner.end, added),
        (None, false) => {
            let tag = tree.raw(root).trim_end_matches("/>").trim_end();
            let end = tree.qualified_name(root);
            patch.replace(tree.span(root), format!("{tag}>{added}</{end}>"));
        }
    }
}

#[cfg(test)]
mod tests {
    use ro_codecs::Limits;

    use super::*;

    fn package(core: Option<&str>) -> Package {
        let types = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>";
        let link = core.map_or(String::new(), |_| {
            format!("<Relationship Id=\"rId1\" Type=\"{CORE_REL}\" Target=\"docProps/core.xml\"/>")
        });
        let rels = format!(
            "<Relationships xmlns=\"{}\">{link}</Relationships>",
            ns::PACKAGE_RELS
        );
        let mut parts = vec![
            ("[Content_Types].xml".to_owned(), types.as_bytes().to_vec()),
            ("_rels/.rels".to_owned(), rels.into_bytes()),
        ];
        parts.extend(core.map(|text| ("docProps/core.xml".to_owned(), text.into())));
        Package::from_parts(parts, Limits::default()).unwrap()
    }

    #[test]
    fn properties_are_added_changed_and_removed() {
        let mut file = package(None);
        let mut wanted = Properties::default();
        wanted.set(Property::Title, "Отчёт <1>");
        wanted.set(Property::Company, "Ромашка & Ко");
        wanted.created = "2026-12-22T10:00:00Z".to_owned();
        write(&mut file, &wanted).unwrap();
        assert_eq!(read(&file), wanted);
        write(&mut file, &Properties::default()).unwrap();
        assert!(read(&file).is_empty());
    }

    #[test]
    fn custom_properties_are_added_changed_and_removed() {
        let mut file = package(None);
        let mut wanted = Properties::default();
        wanted.add_custom("Отдел \"А\"", " Качество & Ко\u{0}");
        wanted.add_custom("Номер", "17");
        write(&mut file, &wanted).unwrap();
        assert_eq!(read(&file), wanted);
        let text = |file: &Package| {
            let part = file.part("docProps/custom.xml").unwrap();
            std::str::from_utf8(part).unwrap().to_owned()
        };
        assert!(text(&file).contains("pid=\"2\"") && text(&file).contains("pid=\"3\""));
        wanted.custom[0].1 = "Продажи".to_owned();
        wanted.add_custom("Срок", "");
        write(&mut file, &wanted).unwrap();
        assert_eq!(read(&file), wanted);
        assert!(text(&file).contains("pid=\"5\"") && !text(&file).contains("pid=\"2\""));
        wanted.custom.remove(0);
        write(&mut file, &wanted).unwrap();
        assert_eq!(read(&file), wanted);
        write(&mut file, &Properties::default()).unwrap();
        assert!(read(&file).is_empty());
    }

    /// Имена людей Office повторяет и вне свойств.
    #[test]
    fn nothing_of_the_author_remains_when_everything_is_removed() {
        let office = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
        let link = |id: u8, kind: &str, target: &str| {
            format!("<Relationship Id=\"rId{id}\" Type=\"{kind}\" Target=\"{target}\"/>")
        };
        let types = "<Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\">\
             <Default Extension=\"rels\" ContentType=\"application/vnd.openxmlformats-package.relationships+xml\"/>\
             <Default Extension=\"xml\" ContentType=\"application/xml\"/></Types>";
        let rels = format!(
            "<Relationships xmlns=\"{}\">{}{}{}</Relationships>",
            ns::PACKAGE_RELS,
            link(1, &format!("{office}/officeDocument"), "xl/workbook.xml"),
            link(2, CORE_REL, "docProps/core.xml"),
            link(3, &format!("{office}/{APP}"), "docProps/app.xml"),
        );
        let core = format!(
            "<c:coreProperties xmlns:c=\"{CORE_XML}\" xmlns:d=\"http://purl.org/dc/elements/1.1/\">\
             <d:title>Тайна</d:title><d:creator>Анна</d:creator></c:coreProperties>"
        );
        let app = format!(
            "<Properties xmlns=\"{APP_XML}\"><TitlesOfParts><v>Тайна</v></TitlesOfParts></Properties>"
        );
        let main = "<workbook xmlns=\"m\" xmlns:mc=\"c\"><fileSharing userName=\"Анна\"/>\
             <mc:AlternateContent><mc:Choice Requires=\"x15\"><absPath url=\"C:\\Users\\Анна\"/></mc:Choice></mc:AlternateContent>\
             <customWorkbookViews><customWorkbookView name=\"Анна\" guid=\"1\"/></customWorkbookViews><sheets/></workbook>";
        let parts = [
            ("[Content_Types].xml", types.to_owned()),
            ("_rels/.rels", rels),
            ("docProps/core.xml", core),
            ("docProps/app.xml", app),
            ("xl/workbook.xml", main.to_owned()),
            (
                "xl/pivot.xml",
                "<pivotCacheDefinition refreshedBy=\"Анна\"/>".to_owned(),
            ),
            (
                "xl/text.xml",
                "<w xmlns:w=\"w\"><w:rPrChange w:id=\"1\" w:author=\"Анна\"/></w>".to_owned(),
            ),
        ];
        let parts = parts.map(|(name, text)| (name.to_owned(), text.into_bytes()));
        let mut file = Package::from_parts(parts.to_vec(), Limits::default()).unwrap();
        write(&mut file, &Properties::default()).unwrap();
        let names: Vec<String> = file.part_names().map(str::to_owned).collect();
        for name in names {
            let text = String::from_utf8_lossy(file.part(&name).unwrap()).into_owned();
            assert!(
                !text.contains("Анна") && !text.contains("Тайна"),
                "{name}: {text}"
            );
        }
        let main = std::str::from_utf8(file.part("xl/workbook.xml").unwrap()).unwrap();
        assert!(main.contains("<sheets/>") && !main.contains("AlternateContent"));
    }

    #[test]
    fn unknown_content_of_the_part_is_kept() {
        let text = format!(
            "<c:coreProperties xmlns:c=\"{CORE_XML}\" xmlns:d=\"http://purl.org/dc/elements/1.1/\">\
             <d:creator>Анна</d:creator><d:language>ru</d:language><d:title/></c:coreProperties>"
        );
        let mut file = package(Some(&text));
        let mut wanted = read(&file);
        assert_eq!(wanted.get(Property::Author), "Анна");
        wanted.set(Property::Author, "");
        wanted.set(Property::Title, "Итоги");
        write(&mut file, &wanted).unwrap();
        assert_eq!(read(&file), wanted);
        let text = std::str::from_utf8(file.part("docProps/core.xml").unwrap()).unwrap();
        assert!(!text.contains("Анна") && text.contains("<d:language>ru</d:language>"));
    }
}
