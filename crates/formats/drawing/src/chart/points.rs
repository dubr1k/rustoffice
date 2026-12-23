//! Точки рядов и подписи категорий.

use ro_charts::DataRange;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::read::value;

/// Наибольшее число точек одного ряда.
pub(super) const MAX_POINTS: usize = 100_000;

/// Узел ссылки и кэш внутри `c:val`, `c:cat` или `c:tx`.
fn reference(tree: &XmlTree, node: NodeId) -> Option<(NodeId, Option<NodeId>)> {
    let found = ["numRef", "strRef"]
        .iter()
        .find_map(|name| tree.child(node, ns::CHART, name))?;
    let cache = ["numCache", "strCache"]
        .iter()
        .find_map(|name| tree.child(found, ns::CHART, name));
    Some((found, cache))
}

pub(super) fn points(tree: &XmlTree, node: NodeId) -> (Option<String>, Vec<Option<String>>) {
    let (formula, cache) = match reference(tree, node) {
        Some((found, cache)) => {
            let formula = tree
                .child(found, ns::CHART, "f")
                .map(|node| tree.text(node));
            (formula, cache)
        }
        None => {
            let literal = ["numLit", "strLit"]
                .iter()
                .find_map(|name| tree.child(node, ns::CHART, name));
            (None, literal)
        }
    };
    let Some(cache) = cache else {
        // Имя ряда бывает записано прямо, без ссылки.
        let own = tree
            .child(node, ns::CHART, "v")
            .map(|node| Some(tree.text(node)));
        return (formula, own.into_iter().collect());
    };
    let count = value(tree, cache, "ptCount")
        .and_then(|count| count.parse::<usize>().ok())
        .unwrap_or(0)
        .min(MAX_POINTS);
    let mut output = vec![None; count];
    for point in tree.children_named(cache, ns::CHART, "pt") {
        let index = tree
            .attribute(point, "idx")
            .and_then(|index| index.parse::<usize>().ok())
            .unwrap_or(0);
        let text = tree
            .child(point, ns::CHART, "v")
            .map(|node| tree.text(node));
        if let Some(slot) = output.get_mut(index) {
            *slot = text;
        }
    }
    (formula, output)
}

pub(super) fn texts(tree: &XmlTree, node: NodeId) -> DataRange<String> {
    let (formula, points) = points(tree, node);
    DataRange {
        formula,
        points: points.into_iter().map(Option::unwrap_or_default).collect(),
    }
}

pub(super) fn numbers(tree: &XmlTree, node: NodeId) -> DataRange<Option<f64>> {
    let (formula, points) = points(tree, node);
    DataRange {
        formula,
        points: points
            .into_iter()
            .map(|point| point.and_then(|text| text.trim().parse().ok()))
            .collect(),
    }
}
