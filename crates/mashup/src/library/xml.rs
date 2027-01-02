//! XML: дерево целиком и таблицы по повторяющимся элементам.

use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::xml::{NodeId, XmlTree};

use super::data::{decoded, named};
use super::{Arguments, Row};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::table::{Names, Table};
use crate::value::{Cell, Value};

const NODE: [&str; 4] = ["Name", "Namespace", "Value", "Attributes"];

pub(super) const TABLE: &[Row] = &[
    ("Xml.Document", 1, 2, |e, a| {
        let tree = parse(&decoded(a.at(0), a.at(1))?)?;
        let root = node(e, &tree, tree.root())?;
        named(&NODE, vec![root])
    }),
    ("Xml.Tables", 1, 3, |e, a| {
        let tree = parse(&decoded(a.at(0), a.at(2))?)?;
        tables(e, &tree)
    }),
];

fn parse(text: &str) -> Result<XmlTree, Fault> {
    let wrong = |_| Fault::format("XML записан с ошибкой", "invalid XML input");
    XmlTree::parse("xml", text.trim_start().as_bytes(), &Limits::default()).map_err(wrong)
}

/// Элемент строкой `Name, Namespace, Value, Attributes`.
fn node(eval: &mut Eval<'_>, tree: &XmlTree, own: NodeId) -> Result<Arc<[Cell]>, Fault> {
    eval.spend(NODE.len())?;
    let mut children = Vec::new();
    for child in tree.elements(own) {
        children.push(node(eval, tree, child)?);
    }
    let value = if children.is_empty() {
        Value::text(tree.text(own))
    } else {
        named(&NODE, children)?
    };
    let attributes = tree.attributes(own).into_iter().map(|own| {
        Arc::from([
            Ok(Value::text(own.local)),
            Ok(Value::text(own.namespace)),
            Ok(Value::text(own.value)),
        ])
    });
    Ok(Arc::from([
        Ok(Value::text(tree.local_name(own))),
        Ok(Value::text(tree.namespace(own))),
        Ok(value),
        Ok(named(
            &["Name", "Namespace", "Value"],
            attributes.collect(),
        )?),
    ]))
}

/// Корень, в котором повторяется один вид элементов, даёт список таблиц
/// `Name, Table`. Иначе сам корень — таблица из одной строки.
fn tables(eval: &mut Eval<'_>, tree: &XmlTree) -> Cell {
    let root = tree.root();
    let groups = groups(tree, &[root]);
    let has_attributes = !attributes(tree, root).is_empty();
    let repeats = groups.iter().any(|(_, own)| own.len() > 1);
    if has_attributes || !repeats {
        return rows(eval, tree, &[root]);
    }
    let mut output = Vec::with_capacity(groups.len());
    for (name, own) in groups {
        output.push(Arc::from([
            Ok(Value::text(name)),
            Ok(rows(eval, tree, &own)?),
        ]));
    }
    named(&["Name", "Table"], output)
}

/// Дочерние элементы по именам в порядке появления.
fn groups(tree: &XmlTree, parents: &[NodeId]) -> Vec<(String, Vec<NodeId>)> {
    let mut output: Vec<(String, Vec<NodeId>)> = Vec::new();
    for parent in parents {
        for child in tree.elements(*parent) {
            let name = tree.local_name(child);
            match output.iter_mut().find(|(own, _)| own == name) {
                Some((_, list)) => list.push(child),
                None => output.push((name.to_owned(), vec![child])),
            }
        }
    }
    output
}

fn attributes(tree: &XmlTree, own: NodeId) -> Vec<(String, String)> {
    let own = tree.attributes(own).into_iter();
    let own = own.filter(|own| own.namespace != "http://www.w3.org/2000/xmlns/");
    own.map(|own| (format!("Attribute:{}", own.local), own.value.to_string()))
        .collect()
}

fn is_plain(tree: &XmlTree, own: NodeId) -> bool {
    tree.elements(own).next().is_none() && attributes(tree, own).is_empty()
}

/// Таблица элементов одного вида: столбцы дают дочерние элементы, их текст и
/// атрибуты. Простой элемент, который не повторяется, — текст, остальные —
/// вложенные таблицы.
fn rows(eval: &mut Eval<'_>, tree: &XmlTree, nodes: &[NodeId]) -> Cell {
    eval.tick()?;
    let groups = groups(tree, nodes);
    // Вид столбца общий для всех строк.
    let is_text: Vec<bool> = groups
        .iter()
        .map(|(name, all)| {
            let is_single = nodes.iter().all(|own| {
                let children = tree.elements(*own);
                children
                    .filter(|child| tree.local_name(*child) == name)
                    .count()
                    < 2
            });
            is_single && all.iter().all(|own| is_plain(tree, *own))
        })
        .collect();
    let mut names: Vec<Arc<str>> = groups
        .iter()
        .map(|(name, _)| name.as_str().into())
        .collect();
    let has_text = groups.is_empty() && nodes.iter().any(|own| !tree.text(*own).trim().is_empty());
    if has_text {
        names.push("Element:Text".into());
    }
    let first = names.len();
    for own in nodes {
        for (name, _) in attributes(tree, *own) {
            if !names[first..].iter().any(|known| **known == *name) {
                names.push(name.into());
            }
        }
    }
    eval.spend(nodes.len() * names.len())?;
    let mut output = Vec::with_capacity(nodes.len());
    for own in nodes {
        let mut cells: Vec<Cell> = Vec::with_capacity(names.len());
        for ((name, _), is_text) in groups.iter().zip(&is_text) {
            let children = tree.elements(*own);
            let children: Vec<NodeId> = children
                .filter(|child| tree.local_name(*child) == name)
                .collect();
            cells.push(Ok(match (children.as_slice(), is_text) {
                ([], _) => Value::Null,
                ([only, ..], true) => Value::text(tree.text(*only)),
                (all, false) => rows(eval, tree, all)?,
            }));
        }
        if has_text {
            cells.push(Ok(Value::text(tree.text(*own))));
        }
        let known = attributes(tree, *own);
        cells.extend(names[first..].iter().map(|name| {
            let own = known.iter().find(|(own, _)| **own == **name);
            Ok(own.map_or(Value::Null, |(_, value)| Value::text(value)))
        }));
        output.push(cells.into());
    }
    Ok(Value::Table(Table::new(Names::new(names)?, output)))
}
