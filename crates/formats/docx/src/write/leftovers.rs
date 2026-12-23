//! Части удалённых рисунков, диаграмм, схем и ссылок. В копии их не остаётся:
//! человек считает удалённое удалённым.

use std::collections::BTreeSet;

use ro_codecs::xml::XmlTree;
use ro_drawing::diagram::{self, Ids};
use ro_opc::{Package, ns};

use crate::DocxError;

/// Отношения, на которые указывает только сам текст документа.
const KINDS: [&str; 10] = [
    "image",
    "chart",
    "chartEx",
    "diagramData",
    "diagramLayout",
    "diagramQuickStyle",
    "diagramColors",
    "hyperlink",
    "oleObject",
    "package",
];

/// Убирает то, на что ссылался прежний документ и не ссылается новый.
/// Лишнее, которое было в файле и раньше, остаётся.
pub(crate) fn sweep(package: &mut Package, origin: &Package) -> Result<(), DocxError> {
    let before = origin.reachable()?;
    for part in &before {
        let is_changed = package.contains(part) && package.part(part)? != origin.part(part)?;
        if !is_changed || origin.relationships(part)?.is_empty() {
            continue;
        }
        let new = links(&package.xml(part)?);
        let gone: Vec<String> = links(&origin.xml(part)?)
            .difference(&new)
            .cloned()
            .collect();
        for id in gone {
            let known = package.relationships(part)?;
            let known = known.into_iter().find(|own| own.id == id);
            let Some(known) = known.filter(|own| KINDS.iter().any(|kind| own.is_kind(kind))) else {
                continue;
            };
            let all = match known.is_kind("diagramData") {
                // Готовый рисунок схемы знает только часть с данными.
                true => {
                    let ids = Ids([id, String::new(), String::new(), String::new()]);
                    diagram::outdated(package, part, &ids, None)?
                }
                false => vec![id],
            };
            for id in all {
                package.remove_relationship(part, &id)?;
            }
        }
    }
    package.sweep(&before)?;
    Ok(())
}

fn links(tree: &XmlTree) -> BTreeSet<String> {
    let nodes = tree.descendants(tree.root());
    let all = nodes.flat_map(|node| tree.attributes(node));
    let all = all.filter(|own| own.namespace == ns::REL);
    all.map(|own| own.value.into_owned()).collect()
}
