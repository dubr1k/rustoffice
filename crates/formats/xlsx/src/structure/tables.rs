//! Таблицы листа: область, фильтр и формулы столбцов.

use ro_codecs::Patch;
use ro_opc::Package;

use super::Patches;
use super::context::{Context, moved, set};
use super::sheet::{filter, sort};
use crate::XlsxError;
use crate::read::SheetPart;

pub(super) fn patches(
    context: &Context,
    source: &Package,
    sheet: &SheetPart,
) -> Result<Patches, XlsxError> {
    let track = context.track(sheet.id);
    let mut output = Patches::new();
    for relationship in source.relationships(&sheet.part)? {
        if !relationship.is_kind("table") || !source.contains(&relationship.target) {
            continue;
        }
        let tree = source.xml(&relationship.target)?;
        let root = tree.root();
        let mut patch = Patch::new();
        let text = tree.attribute(root, "ref").unwrap_or_default();
        // Таблицу целиком книга удалить не даёт.
        if let Some(area) = moved(&text, &track)? {
            set(&tree, root, "ref", &area, &mut patch);
        }
        for node in tree.elements(root) {
            match tree.local_name(node) {
                "autoFilter" => filter(&tree, node, &track, &mut patch)?,
                "sortState" => sort(&tree, node, &track, &mut patch)?,
                _ => {}
            }
        }
        for node in tree.descendants(root) {
            let name = tree.local_name(node);
            if matches!(name, "calculatedColumnFormula" | "totalsRowFormula") {
                context.text(&tree, node, Some(sheet.id), &mut patch)?;
            }
        }
        output.push((relationship.target, patch));
    }
    Ok(output)
}
