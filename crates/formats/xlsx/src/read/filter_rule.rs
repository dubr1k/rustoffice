//! Условия отбора, кроме перечня значений. Незнакомый атрибут оставляет
//! фильтр исходному приложению.

use ro_calc::Relation;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_sheets::{ColumnFilter, Join, Test, Top};

use super::{flag, number};
use crate::text;

/// Имена сравнений в файле. Без имени — равно.
pub(crate) const RELATIONS: [(Relation, &str); 6] = [
    (Relation::Equal, "equal"),
    (Relation::NotEqual, "notEqual"),
    (Relation::Greater, "greaterThan"),
    (Relation::GreaterEqual, "greaterThanOrEqual"),
    (Relation::Less, "lessThan"),
    (Relation::LessEqual, "lessThanOrEqual"),
];

pub(super) fn read(tree: &XmlTree, node: NodeId) -> Option<ColumnFilter> {
    let has_only = |node, names: &[&str]| {
        let attributes = tree.attributes(node);
        attributes
            .iter()
            .all(|known| known.namespace.is_empty() && names.contains(&known.local))
    };
    if !tree.is(node, ns::SHEET, tree.local_name(node)) {
        return None;
    }
    match tree.local_name(node) {
        "filters" if has_only(node, &["blank"]) => Some(ColumnFilter::Blank),
        "customFilters" if has_only(node, &["and"]) => {
            let tests: Option<Vec<Test>> = tree
                .elements(node)
                .map(|node| {
                    let is_known = tree.is(node, ns::SHEET, "customFilter")
                        && has_only(node, &["operator", "val"]);
                    is_known.then(|| test(tree, node))?
                })
                .collect();
            let join = match flag(tree, node, "and") {
                Some(true) => Join::And,
                _ => Join::Or,
            };
            let mut tests = tests?.into_iter();
            let (first, second) = (tests.next()?, tests.next());
            tests.next().is_none().then_some(ColumnFilter::Tests {
                first,
                second: second.map(|test| (join, test)),
            })
        }
        "top10" if has_only(node, &["top", "percent", "val", "filterVal"]) => {
            let count: f64 = number(tree, node, "val")?;
            (count.fract() == 0.0 && (1.0..=500.0).contains(&count)).then_some(())?;
            Some(ColumnFilter::Top(Top {
                count: count as u32,
                is_percent: flag(tree, node, "percent") == Some(true),
                is_bottom: flag(tree, node, "top") == Some(false),
            }))
        }
        "dynamicFilter" if has_only(node, &["type", "val", "maxVal"]) => {
            match tree.attribute(node, "type")?.as_ref() {
                "aboveAverage" => Some(ColumnFilter::Average { is_above: true }),
                "belowAverage" => Some(ColumnFilter::Average { is_above: false }),
                "Q1" => Some(ColumnFilter::Quarter(1)),
                "Q2" => Some(ColumnFilter::Quarter(2)),
                "Q3" => Some(ColumnFilter::Quarter(3)),
                "Q4" => Some(ColumnFilter::Quarter(4)),
                _ => None,
            }
        }
        _ => None,
    }
}

fn test(tree: &XmlTree, node: NodeId) -> Option<Test> {
    let name = tree.attribute(node, "operator");
    let name = name.as_deref().unwrap_or("equal");
    let (relation, _) = RELATIONS.into_iter().find(|(_, known)| *known == name)?;
    let operand = text::decode(&tree.attribute(node, "val")?).into_owned();
    Some(Test { relation, operand })
}
