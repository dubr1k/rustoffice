//! Замены в одной части пакета.

use ro_codecs::Patch;
use ro_codecs::xml::{Attribute, NodeId, NodeKind, XmlTree};

use crate::{address, words};
use ro_codecs::measure::{percent, points, whole};

/// Чьи значения переводятся.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Family {
    Words,
    Chart,
    /// Рисунки, фигуры и слайды: доли в тысячных процента.
    Drawing,
    Other,
}

impl Family {
    fn of(namespace: &str) -> Self {
        let usual = address::usual(namespace);
        let namespace = usual.as_deref().unwrap_or(namespace);
        let rest = namespace.strip_prefix("http://schemas.openxmlformats.org/");
        match rest.unwrap_or_default() {
            "wordprocessingml/2006/main" => Self::Words,
            "drawingml/2006/chart" => Self::Chart,
            "presentationml/2006/main" => Self::Drawing,
            rest if rest.starts_with("drawingml/2006/") => Self::Drawing,
            _ => Self::Other,
        }
    }
}

/// Имена и подписи, которые случайно похожи на долю.
const TEXTS: [&str; 6] = ["name", "descr", "title", "typeface", "action", "tooltip"];

/// Размеры и отступы фигур: в файле без единиц это EMU.
const LENGTHS: [&str; 16] = [
    "x", "y", "cx", "cy", "w", "pos", "marL", "marR", "indent", "lIns", "tIns", "rIns", "bIns",
    "blurRad", "dist", "rad",
];
const EMU: f64 = 12_700.0;

pub fn relaxed(tree: &XmlTree) -> Patch {
    let mut patch = Patch::new();
    let root = tree.root();
    for node in std::iter::once(root).chain(tree.descendants(root)) {
        // Адрес в тексте документа — слова автора, их менять нельзя.
        if tree.kind(node) != NodeKind::Element {
            continue;
        }
        let tag = tree.open_tag(node);
        for (range, text) in address::replacements(&tree.source()[tag.clone()]) {
            patch.replace(tag.start + range.start..tag.start + range.end, text);
        }
        let family = Family::of(tree.namespace(node));
        for attribute in tree.attributes(node) {
            if node == root && attribute.local == "conformance" {
                patch.replace(attribute.full_range, "");
                continue;
            }
            change(tree, node, family, &attribute, &mut patch);
        }
        match family {
            Family::Words => rename(tree, node, &mut patch),
            Family::Drawing if tree.local_name(node) == "posOffset" => {
                let size = points(tree.text(node).trim());
                if let (Some(size), Some(inner)) = (size, tree.inner(node)) {
                    patch.replace(inner, whole(size * EMU));
                }
            }
            _ => {}
        }
    }
    patch
}

fn change(
    tree: &XmlTree,
    node: NodeId,
    family: Family,
    attribute: &Attribute<'_>,
    patch: &mut Patch,
) {
    let (element, name, value) = (tree.local_name(node), attribute.local, &*attribute.value);
    let changed = match family {
        Family::Words => words::value(element, name, value),
        Family::Chart => percent(value).filter(|_| name == "val").map(whole),
        Family::Drawing if TEXTS.contains(&name) || element == "strVal" => None,
        Family::Drawing => {
            let share = percent(value).map(|share| share * 1000.0);
            let size = points(value).filter(|_| LENGTHS.contains(&name));
            share.or(size.map(|size| size * EMU)).map(whole)
        }
        Family::Other => None,
    };
    if let Some(changed) = changed {
        patch.replace(attribute.value_range.clone(), changed);
    }
    if family == Family::Words
        && let Some(renamed) = words::attribute(element, name)
    {
        // Пробел, префикс, имя, знак равенства и кавычка.
        let head = attribute.full_range.start..attribute.value_range.start;
        let start = tree.source()[head.clone()].rfind(name);
        if let Some(start) = start.map(|start| head.start + start) {
            patch.replace(start..start + name.len(), renamed);
        }
    }
}

/// Меняет имя элемента в открывающем и закрывающем тегах.
fn rename(tree: &XmlTree, node: NodeId, patch: &mut Patch) {
    let parent = tree
        .parent(node)
        .map_or("", |parent| tree.local_name(parent));
    let name = tree.local_name(node);
    let Some(renamed) = words::element(parent, name) else {
        return;
    };
    let prefix = tree.prefix(node).len();
    let start = tree.open_tag(node).start + 1 + prefix;
    patch.replace(start..start + name.len(), renamed);
    if let Some(inner) = tree.inner(node) {
        let start = inner.end + 2 + prefix;
        patch.replace(start..start + name.len(), renamed);
    }
}
