//! Части книги: имена листов, определённые имена и источники сводных таблиц.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};

use super::Patches;
use super::context::{Context, moved, set, set_text};
use crate::XlsxError;
use crate::read::number;

pub(super) fn patches(
    context: &Context,
    source: &Package,
    main: &str,
    tree: &XmlTree,
) -> Result<Patches, XlsxError> {
    let sheets = context.sheets();
    let mut patch = Patch::new();
    let root = tree.root();
    if let Some(list) = tree.child(root, ns::SHEET, "sheets") {
        let nodes = tree.children_named(list, ns::SHEET, "sheet");
        for (node, sheet) in nodes.zip(sheets) {
            let known = tree.attribute(node, "name").unwrap_or_default();
            // Служебные знаки в имени записаны кодом, такое имя не менялось.
            let name = context.new_name(sheet.id);
            if crate::text::decode(&known) != name {
                set(tree, node, "name", name, &mut patch);
            }
        }
    }
    if let Some(list) = tree.child(root, ns::SHEET, "definedNames") {
        names(context, tree, list, &mut patch)?;
    }
    let mut output = vec![(main.to_owned(), patch)];
    for relationship in source.relationships(main)? {
        let is_known =
            relationship.is_kind("pivotCacheDefinition") || relationship.is_kind("connections");
        if !is_known || !source.contains(&relationship.target) {
            continue;
        }
        let tree = source.xml(&relationship.target)?;
        let mut patch = Patch::new();
        sources(context, &tree, tree.root(), &mut patch)?;
        for node in tree.descendants(tree.root()) {
            if tree.local_name(node) == "parameter" {
                context.attribute(&tree, node, "cell", None, &mut patch)?;
            }
        }
        output.push((relationship.target, patch));
    }
    if let Some(part) = source.related("", "extended-properties")?
        && source.contains(&part)
    {
        output.push((part.clone(), titles(context, &source.xml(&part)?)));
    }
    Ok(output)
}

fn names(
    context: &Context,
    tree: &XmlTree,
    list: NodeId,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    let sheets = context.sheets();
    for node in tree.children_named(list, ns::SHEET, "definedName") {
        let home = number::<usize>(tree, node, "localSheetId")
            .and_then(|index| sheets.get(index))
            .map(|sheet| sheet.id);
        let text = tree.text(node);
        if text.trim().is_empty() {
            continue;
        }
        let updated = context.name(&text, home)?;
        // Служебное имя без своей области, например области печати, не нужно.
        let is_service = tree
            .attribute(node, "name")
            .is_some_and(|name| name.starts_with("_xlnm."));
        if is_service && updated.contains("#REF!") && !text.contains("#REF!") {
            patch.delete(tree.span(node));
        } else {
            set_text(tree, node, &updated, patch);
        }
    }
    Ok(())
}

/// Источники данных, у которых лист и область записаны отдельно.
pub(super) fn sources(
    context: &Context,
    tree: &XmlTree,
    top: NodeId,
    patch: &mut Patch,
) -> Result<(), XlsxError> {
    for node in tree.descendants(top) {
        let is_source = matches!(
            tree.local_name(node),
            "worksheetSource" | "rangeSet" | "dataRef"
        );
        // Область в другой книге.
        if !is_source || tree.attribute_ns(node, ns::REL, "id").is_some() {
            continue;
        }
        let sheet = tree
            .attribute(node, "sheet")
            .and_then(|name| context.sheet_by_name(&name));
        let Some(sheet) = sheet else { continue };
        set(tree, node, "sheet", context.new_name(sheet), patch);
        if let Some(text) = tree.attribute(node, "ref")
            && let Some(area) = moved(&text, &context.track(sheet))?
        {
            set(tree, node, "ref", &area, patch);
        }
    }
    Ok(())
}

/// Названия листов в сведениях о файле. Они стоят первыми в перечне.
fn titles(context: &Context, tree: &XmlTree) -> Patch {
    let mut patch = Patch::new();
    let mut nodes = tree.descendants(tree.root());
    let Some(list) = nodes.find(|node| tree.local_name(*node) == "TitlesOfParts") else {
        return patch;
    };
    let titles = tree
        .descendants(list)
        .filter(|node| tree.local_name(*node) == "lpstr");
    for node in titles.take(context.sheets().len()) {
        let text = tree.text(node);
        if let Some(sheet) = context.sheet_by_name(&text) {
            set_text(tree, node, context.new_name(sheet), &mut patch);
        }
    }
    patch
}
