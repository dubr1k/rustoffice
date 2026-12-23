use std::collections::HashSet;

use ro_codecs::xml::XmlTree;
use ro_opc::ns;

use super::number;

/// Метаданные ячеек. Нужны, чтобы отличить динамический массив от старой
/// формулы Ctrl+Shift+Enter.
#[derive(Debug, Default)]
pub(crate) struct Metadata {
    /// Номера `cm`, которые означают динамический массив. Счёт с единицы.
    dynamic: HashSet<u32>,
}

impl Metadata {
    pub fn read(tree: &XmlTree) -> Self {
        let root = tree.root();
        let types: Vec<String> = tree
            .child(root, ns::SHEET, "metadataTypes")
            .map(|list| {
                tree.children_named(list, ns::SHEET, "metadataType")
                    .map(|node| {
                        tree.attribute(node, "name")
                            .unwrap_or_default()
                            .into_owned()
                    })
                    .collect()
            })
            .unwrap_or_default();
        let flags: Vec<bool> = tree
            .children_named(root, ns::SHEET, "futureMetadata")
            .filter(|node| tree.attribute(*node, "name").as_deref() == Some("XLDAPR"))
            .flat_map(|node| {
                tree.children_named(node, ns::SHEET, "bk")
                    .collect::<Vec<_>>()
            })
            .map(|block| {
                tree.descendants(block).any(|node| {
                    tree.local_name(node) == "dynamicArrayProperties"
                        && matches!(
                            tree.attribute(node, "fDynamic").as_deref(),
                            Some("1" | "true")
                        )
                })
            })
            .collect();
        let mut dynamic = HashSet::new();
        if let Some(list) = tree.child(root, ns::SHEET, "cellMetadata") {
            for (index, block) in tree.children_named(list, ns::SHEET, "bk").enumerate() {
                let found = tree.children_named(block, ns::SHEET, "rc").any(|node| {
                    let kind =
                        number::<usize>(tree, node, "t").and_then(|kind| kind.checked_sub(1));
                    let value = number::<usize>(tree, node, "v").unwrap_or(0);
                    kind.and_then(|kind| types.get(kind)).map(String::as_str) == Some("XLDAPR")
                        && flags.get(value).copied().unwrap_or(false)
                });
                if found {
                    dynamic.insert(index as u32 + 1);
                }
            }
        }
        Self { dynamic }
    }

    pub fn is_dynamic(&self, index: Option<u32>) -> bool {
        index.is_some_and(|index| self.dynamic.contains(&index))
    }

    /// Номер, под которым уже описан динамический массив.
    pub fn dynamic_index(&self) -> Option<u32> {
        self.dynamic.iter().min().copied()
    }
}
