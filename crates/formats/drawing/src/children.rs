//! Замена дочерних элементов с соблюдением порядка схемы.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};

/// Порядок элементов внутри `spPr` и `bgPr`.
pub const PROPERTIES: &[&str] = &[
    "xfrm",
    "custGeom",
    "prstGeom",
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
    "ln",
    "effectLst",
    "effectDag",
    "scene3d",
    "sp3d",
    "extLst",
];
pub const FILLS: &[&str] = &[
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
];
/// Порядок внутри `rPr`.
pub const RUN: &[&str] = &[
    "ln",
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
    "effectLst",
    "effectDag",
    "highlight",
    "uLnTx",
    "uLn",
    "uFillTx",
    "uFill",
    "latin",
    "ea",
    "cs",
    "sym",
    "hlinkClick",
    "hlinkMouseOver",
    "rtl",
    "extLst",
];
/// Порядок внутри `pPr`.
pub const PARAGRAPH: &[&str] = &[
    "lnSpc",
    "spcBef",
    "spcAft",
    "buClrTx",
    "buClr",
    "buSzTx",
    "buSzPct",
    "buSzPts",
    "buFontTx",
    "buFont",
    "buNone",
    "buAutoNum",
    "buChar",
    "buBlip",
    "tabLst",
    "defRPr",
    "extLst",
];
/// Порядок внутри `tcPr`.
pub const CELL: &[&str] = &[
    "lnL",
    "lnR",
    "lnT",
    "lnB",
    "lnTlToBr",
    "lnBlToTr",
    "cell3D",
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
    "headers",
    "extLst",
];
/// Порядок внутри `tblPr`.
pub const TABLE: &[&str] = &[
    "noFill",
    "solidFill",
    "gradFill",
    "blipFill",
    "pattFill",
    "grpFill",
    "effectLst",
    "effectDag",
    "tableStyle",
    "tableStyleId",
    "extLst",
];
/// Порядок внутри `ln`.
pub const LINE: &[&str] = &[
    "noFill",
    "solidFill",
    "gradFill",
    "pattFill",
    "prstDash",
    "custDash",
    "round",
    "bevel",
    "miter",
    "headEnd",
    "tailEnd",
    "extLst",
];

/// Собирает замены в одном родителе и записывает их вместе.
pub struct Children<'a> {
    tree: &'a XmlTree,
    parent: NodeId,
    order: &'static [&'static str],
    edits: Vec<(Vec<&'static str>, String)>,
}

impl<'a> Children<'a> {
    pub fn new(tree: &'a XmlTree, parent: NodeId, order: &'static [&'static str]) -> Self {
        Self {
            tree,
            parent,
            order,
            edits: Vec::new(),
        }
    }

    /// Убирает элементы `names` и ставит `xml` на их место в порядке схемы.
    /// Пустая строка только удаляет.
    pub fn set(&mut self, names: &[&'static str], xml: String) {
        self.edits.push((names.to_vec(), xml));
    }

    fn rank(&self, name: &str) -> usize {
        let found = self.order.iter().position(|known| *known == name);
        found.unwrap_or(self.order.len())
    }

    pub fn write(mut self, patch: &mut Patch) {
        if self.edits.is_empty() {
            return;
        }
        let edits = std::mem::take(&mut self.edits);
        let mut edits: Vec<(usize, Vec<&str>, String)> = edits
            .into_iter()
            .map(|(names, xml)| {
                let rank = names.iter().map(|name| self.rank(name)).min();
                (rank.unwrap_or(0), names, xml)
            })
            .collect();
        edits.sort_by_key(|(rank, ..)| *rank);
        let (tree, parent) = (self.tree, self.parent);
        let Some(inner) = tree.inner(parent) else {
            let content: String = edits.into_iter().map(|(.., xml)| xml).collect();
            if content.is_empty() {
                return;
            }
            let tag = tree.open_tag(parent);
            let name = tree.qualified_name(parent);
            patch.replace(tag.end - 2..tag.end, format!(">{content}</{name}>"));
            return;
        };
        let nodes: Vec<NodeId> = tree.elements(parent).collect();
        for (rank, names, xml) in edits {
            let is_known = |node: &&NodeId| names.contains(&tree.local_name(**node));
            let mut known = nodes.iter().filter(is_known);
            match known.next() {
                Some(first) => patch.replace(tree.span(*first), xml),
                None if !xml.is_empty() => {
                    let next = nodes
                        .iter()
                        .find(|node| self.rank(tree.local_name(**node)) > rank);
                    let at = next.map_or(inner.end, |node| tree.span(*node).start);
                    patch.insert(at, xml);
                }
                None => {}
            }
            for extra in known {
                patch.delete(tree.span(*extra));
            }
        }
    }
}
