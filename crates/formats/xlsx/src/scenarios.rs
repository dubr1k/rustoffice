//! Сценарии листа. Нетронутые остаются своей исходной записью.

use ro_calc::{Cell, ErrorKind, Value};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_opc::ns;
use ro_sheets::Scenario;

use crate::read::flag;
use crate::text::{decode, escape_marks};
use crate::write::{UP_TO_DRAWING, after};

const LIST: &str = "scenarios";

fn known(tree: &XmlTree) -> Vec<(NodeId, Scenario)> {
    let list = tree.child(tree.root(), ns::SHEET, LIST);
    let nodes = list.into_iter();
    let nodes = nodes.flat_map(|list| tree.children_named(list, ns::SHEET, "scenario"));
    let read = |node: NodeId| {
        let text = |name: &str| {
            let value = tree.attribute(node, name);
            value
                .map(|value| decode(&value).into_owned())
                .unwrap_or_default()
        };
        let cells = tree.children_named(node, ns::SHEET, "inputCells");
        // Удалённую в Excel ячейку сценарий больше не меняет.
        let cells = cells.filter(|cell| flag(tree, *cell, "deleted") != Some(true));
        let cells = cells.filter_map(|cell| {
            let place = Cell::parse(&tree.attribute(cell, "r")?)?;
            Some((place, value(&decode(&tree.attribute(cell, "val")?))))
        });
        let own = Scenario {
            name: text("name"),
            comment: text("comment"),
            user: text("user"),
            cells: cells.collect(),
            is_locked: flag(tree, node, "locked").unwrap_or(false),
            is_hidden: flag(tree, node, "hidden").unwrap_or(false),
        };
        (node, own)
    };
    nodes.map(read).collect()
}

/// Excel хранит значения текстом без указания типа.
pub fn value(text: &str) -> Value {
    match text {
        "" => Value::Blank,
        "TRUE" => Value::Bool(true),
        "FALSE" => Value::Bool(false),
        _ => match text.parse::<f64>() {
            Ok(number) if number.is_finite() => Value::Number(number),
            _ => ErrorKind::parse(text).map_or_else(|| Value::from(text), Value::from),
        },
    }
}

/// Значение изменяемой ячейки в сценарии Excel.
pub fn written(value: &Value) -> String {
    match value {
        Value::Blank => String::new(),
        Value::Number(number) => number.to_string(),
        Value::Bool(true) => "TRUE".to_owned(),
        Value::Bool(false) => "FALSE".to_owned(),
        Value::Text(text) => text.to_string(),
        Value::Error(kind) => kind.code().to_owned(),
        _ => String::new(),
    }
}

pub(crate) fn read(tree: &XmlTree) -> Vec<Scenario> {
    known(tree).into_iter().map(|(_, own)| own).collect()
}

/// Текст «12» и число 12 в файле неразличимы.
pub(crate) fn looks_same(a: &[Scenario], b: &[Scenario]) -> bool {
    let plain = |list: &[Scenario]| -> Vec<Scenario> {
        let list = list.iter().cloned();
        list.map(|mut own| {
            let cells = own.cells.iter_mut();
            cells.for_each(|(_, known)| *known = value(&written(known)));
            own
        })
        .collect()
    };
    plain(a) == plain(b)
}

pub(crate) fn write(tree: &XmlTree, wanted: &[Scenario], patch: &mut Patch) {
    let p = tree.prefix(tree.root());
    let list = tree.child(tree.root(), ns::SHEET, LIST);
    if wanted.is_empty() {
        if let Some(list) = list {
            patch.delete(tree.span(list));
        }
        return;
    }
    let known = known(tree);
    let mut body = String::new();
    for own in wanted {
        match known.iter().find(|(_, known)| known == own) {
            Some((node, _)) => body.push_str(tree.raw(*node)),
            None => body.push_str(&item(p, own)),
        }
    }
    // Номера показанного и текущего сценария после правки уже неверны.
    let results = list.and_then(|list| tree.attribute(list, "sqref"));
    let results = results.map(|area| format!(" sqref=\"{}\"", escape_attribute(&area)));
    let results = results.unwrap_or_default();
    let xml = format!("<{p}{LIST} current=\"0\"{results}>{body}</{p}{LIST}>");
    match list {
        Some(list) => patch.replace(tree.span(list), xml),
        None => {
            let at = UP_TO_DRAWING.iter().position(|name| *name == LIST);
            let place = after(tree, &UP_TO_DRAWING[..at.unwrap_or_default()]);
            patch.insert(place, xml);
        }
    }
}

fn item(p: &str, own: &Scenario) -> String {
    let mut attributes = format!(" name=\"{}\"", encoded(&own.name));
    for (name, is_on) in [("locked", own.is_locked), ("hidden", own.is_hidden)] {
        if is_on {
            attributes.push_str(&format!(" {name}=\"1\""));
        }
    }
    attributes.push_str(&format!(" count=\"{}\"", own.cells.len()));
    for (name, text) in [("user", &own.user), ("comment", &own.comment)] {
        if !text.is_empty() {
            attributes.push_str(&format!(" {name}=\"{}\"", encoded(text)));
        }
    }
    let cells = own.cells.iter().map(|(cell, value)| {
        let value = encoded(&written(value));
        format!("<{p}inputCells r=\"{cell}\" val=\"{value}\"/>")
    });
    let cells: String = cells.collect();
    format!("<{p}scenario{attributes}>{cells}</{p}scenario>")
}

fn encoded(text: &str) -> String {
    escape_attribute(&escape_marks(text))
}
