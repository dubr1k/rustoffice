//! Объединённые области листа.

use std::collections::BTreeSet;

use ro_calc::Range;
use ro_codecs::Patch;
use ro_codecs::xml::XmlTree;
use ro_opc::ns;
use ro_sheets::SheetLayout;

use super::after;

pub(super) fn write(tree: &XmlTree, layout: &SheetLayout, patch: &mut Patch) {
    let root = tree.root();
    let list = tree.child(root, ns::SHEET, "mergeCells");
    let nodes: Vec<_> = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SHEET, "mergeCell"))
        .filter_map(|node| Some((Range::parse(&tree.attribute(node, "ref")?)?, node)))
        .collect();
    let known: BTreeSet<Range> = nodes.iter().map(|(range, _)| *range).collect();
    let wanted: BTreeSet<Range> = layout.merged.iter().copied().collect();
    if known == wanted {
        return;
    }
    let p = tree.prefix(root);
    let kept = nodes.iter().filter(|(range, _)| wanted.contains(range));
    let mut body: String = kept.map(|(_, node)| tree.raw(*node)).collect();
    for range in wanted.difference(&known) {
        body.push_str(&format!("<{p}mergeCell ref=\"{range}\"/>"));
    }
    let count = wanted.len();
    let xml = match count {
        0 => String::new(),
        _ => format!("<{p}mergeCells count=\"{count}\">{body}</{p}mergeCells>"),
    };
    match list {
        Some(node) => patch.replace(tree.span(node), xml),
        None => {
            let place = after(
                tree,
                &[
                    "sheetData",
                    "sheetCalcPr",
                    "sheetProtection",
                    "protectedRanges",
                    "scenarios",
                    "autoFilter",
                    "sortState",
                    "dataConsolidate",
                    "customSheetViews",
                ],
            );
            patch.insert(place, xml);
        }
    }
}
