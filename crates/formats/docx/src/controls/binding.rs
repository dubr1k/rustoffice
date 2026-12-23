//! Связь элемента с данными внутри файла. Word показывает значение из данных,
//! поэтому новое значение записывается и в них.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_opc::{Package, ns};
use ro_writer::Binding;

use crate::DocxError;
use crate::read::attribute;

/// Свойства файла: основные и дополнительные.
const PROPERTIES: [&str; 2] = [
    "{6C3C8BC8-F283-45AE-878A-BAB7291924A1}",
    "{6668398D-A668-4E3E-A5EB-62B293D839F1}",
];

fn node(tree: &XmlTree, properties: NodeId) -> Option<NodeId> {
    let mut all = tree.elements(properties);
    all.find(|node| tree.local_name(*node) == "dataBinding")
}

pub(super) fn read(tree: &XmlTree, properties: NodeId) -> Binding {
    let Some(node) = node(tree, properties) else {
        return Binding::None;
    };
    let store = attribute(tree, node, "storeItemID").unwrap_or_default();
    let mut known = PROPERTIES.iter();
    match known.any(|own| own.eq_ignore_ascii_case(&store)) {
        true => Binding::Properties,
        false => Binding::Data,
    }
}

/// Записывает значение в связанные данные. Если связь никуда не ведёт, Word
/// берёт текст элемента, и менять нечего.
pub(super) fn update(
    package: &mut Package,
    main: &str,
    tree: &XmlTree,
    control: NodeId,
    value: &str,
) -> Result<(), DocxError> {
    let properties = tree.child(control, ns::WORD, "sdtPr");
    let Some(node) = properties.and_then(|own| node(tree, own)) else {
        return Ok(());
    };
    let store = attribute(tree, node, "storeItemID").unwrap_or_default();
    let path = attribute(tree, node, "xpath").unwrap_or_default();
    let spaces = attribute(tree, node, "prefixMappings").unwrap_or_default();
    let Some(part) = part(package, main, &store)? else {
        return Ok(());
    };
    let data = package.xml(&part)?;
    let Some(place) = find(&data, &path, &spaces) else {
        return Ok(());
    };
    // Элемент с вложенными данными текстом не заменяется.
    if data.elements(place).next().is_some() || data.text(place) == value {
        return Ok(());
    }
    let text = escape_text(value);
    let mut patch = Patch::new();
    match data.inner(place) {
        Some(inner) => patch.replace(inner, text),
        None => {
            let open = &data.source()[data.open_tag(place)];
            let open = open.trim_end_matches("/>");
            let name = data.qualified_name(place);
            patch.replace(data.span(place), format!("{open}>{text}</{name}>"));
        }
    }
    package.patch(&part, patch)?;
    Ok(())
}

/// Часть с данными по её номеру.
fn part(package: &Package, main: &str, store: &str) -> Result<Option<String>, DocxError> {
    if store.is_empty() {
        return Ok(None);
    }
    for relation in package.relationships(main)? {
        let is_data = relation.is_kind("customXml") && !relation.is_external();
        if !is_data || !package.contains(&relation.target) {
            continue;
        }
        for about in package.relationships(&relation.target)? {
            if !about.is_kind("customXmlProps") || !package.contains(&about.target) {
                continue;
            }
            let Ok(tree) = package.xml(&about.target) else {
                continue;
            };
            let id = tree.attribute(tree.root(), "itemID");
            if id.is_some_and(|id| id.eq_ignore_ascii_case(store)) {
                return Ok(Some(relation.target));
            }
        }
    }
    Ok(None)
}

/// Элемент по пути вида `/ns0:form[1]/ns0:name[1]`. Других путей Word сам не
/// создаёт.
fn find(tree: &XmlTree, path: &str, spaces: &str) -> Option<NodeId> {
    let space = |prefix: &str| {
        let start = spaces.find(&format!("xmlns:{prefix}="))? + "xmlns:=".len() + prefix.len();
        let rest = &spaces[start..];
        let quote = rest
            .chars()
            .next()
            .filter(|own| ['"', '\''].contains(own))?;
        rest[1..].split(quote).next()
    };
    let mut place: Option<NodeId> = None;
    for step in path.strip_prefix('/')?.split('/') {
        let (name, number) = match step.split_once('[') {
            Some((name, rest)) => (name, rest.strip_suffix(']')?.parse::<usize>().ok()?),
            None => (step, 1),
        };
        let (space, name) = match name.split_once(':') {
            Some((prefix, name)) => (space(prefix)?, name),
            None => ("", name),
        };
        let is_it = |node: &NodeId| tree.is(*node, space, name);
        place = Some(match place {
            None => Some(tree.root()).filter(|root| number == 1 && is_it(root))?,
            Some(parent) => {
                let mut all = tree.elements(parent).filter(is_it);
                all.nth(number.checked_sub(1)?)?
            }
        });
    }
    place
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_codecs::Limits;

    #[test]
    fn paths_lead_to_elements() {
        let xml = b"<f xmlns=\"urn:a\"><n>1</n><n>2</n></f>";
        let tree = XmlTree::parse("item1.xml", xml, &Limits::default()).unwrap();
        let spaces = "xmlns:ns0='urn:a'";
        let found = find(&tree, "/ns0:f[1]/ns0:n[2]", spaces).unwrap();
        assert_eq!(tree.text(found), "2");
        assert!(find(&tree, "/ns0:f[1]/ns0:n[3]", spaces).is_none());
        assert!(find(&tree, "//n", spaces).is_none());
    }
}
