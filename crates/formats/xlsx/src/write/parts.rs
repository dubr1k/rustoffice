//! Новые части пакета и дополнение прежних.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::Package;

pub(super) const HEAD: &str = "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n";

/// Имя новой части с наименьшим свободным номером.
pub(super) fn free_part(package: &Package, stem: &str, extension: &str) -> String {
    (1u32..)
        .map(|number| format!("{stem}{number}.{extension}"))
        .find(|name| !package.contains(name))
        .unwrap_or_default()
}

/// Дописывает записи в конец элемента.
pub(super) fn append(tree: &XmlTree, parent: NodeId, xml: &str, patch: &mut Patch) {
    if xml.is_empty() {
        return;
    }
    match tree.inner(parent) {
        Some(inner) => patch.insert(inner.end, xml.to_owned()),
        None => {
            let open = tree.raw(parent).trim_end_matches("/>").trim_end();
            let name = tree.qualified_name(parent);
            patch.replace(tree.span(parent), format!("{open}>{xml}</{name}>"));
        }
    }
}
