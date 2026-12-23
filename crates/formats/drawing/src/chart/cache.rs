//! Сохранённые в файле точки: ссылки на ячейки и их прежние значения.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_text};
use ro_opc::ns;

use super::points::points;

/// Ссылка диаграммы на ячейки вместе с сохранёнными точками.
#[derive(Debug, Clone, PartialEq)]
pub struct CachedReference {
    node: NodeId,
    pub formula: String,
    /// Точки хранятся числами, а не подписями.
    pub numeric: bool,
    pub points: Vec<Option<String>>,
}

/// Все ссылки диаграммы: ряды, категории, названия.
pub fn references(tree: &XmlTree) -> Vec<CachedReference> {
    tree.descendants(tree.root())
        .filter(|node| tree.is(*node, ns::CHART, "numRef") || tree.is(*node, ns::CHART, "strRef"))
        .filter_map(|node| {
            let parent = tree.parent(node)?;
            let (formula, points) = points(tree, parent);
            Some(CachedReference {
                node,
                formula: formula?,
                numeric: tree.is(node, ns::CHART, "numRef"),
                points,
            })
        })
        .collect()
}

/// Заменяет сохранённые точки ссылки. Формат чисел остаётся прежним.
pub fn replace_points(
    tree: &XmlTree,
    reference: &CachedReference,
    points: &[Option<String>],
    patch: &mut Patch,
) {
    let prefix = tree.prefix(reference.node);
    let name = if reference.numeric {
        "numCache"
    } else {
        "strCache"
    };
    let cache = tree.child(reference.node, ns::CHART, name);
    let format = cache
        .and_then(|cache| tree.child(cache, ns::CHART, "formatCode"))
        .map_or("", |node| tree.raw(node));
    let items: String = points
        .iter()
        .enumerate()
        .filter_map(|(index, point)| {
            let text = escape_text(point.as_ref()?);
            Some(format!(
                "<{prefix}pt idx=\"{index}\"><{prefix}v>{text}</{prefix}v></{prefix}pt>"
            ))
        })
        .collect();
    let count = points.len();
    let xml = format!(
        "<{prefix}{name}>{format}<{prefix}ptCount val=\"{count}\"/>{items}</{prefix}{name}>"
    );
    match cache {
        Some(cache) => patch.replace(tree.span(cache), xml),
        None => {
            if let Some(formula) = tree.child(reference.node, ns::CHART, "f") {
                patch.insert(tree.span(formula).end, xml);
            }
        }
    }
}
