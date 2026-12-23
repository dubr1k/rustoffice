//! Основная библиотека функций XPath 1.0.

use crate::XPathError;
use crate::evaluate::{Context, Evaluator};
use crate::node;
use crate::value::Value;

pub fn call(
    evaluator: &Evaluator<'_>,
    name: &str,
    mut values: Vec<Value>,
    context: Context,
) -> Result<Value, XPathError> {
    let tree = evaluator.tree;
    let allowed = match name {
        "last" | "position" | "true" | "false" => 0..=0,
        "string" | "number" | "string-length" | "normalize-space" | "name" | "local-name"
        | "namespace-uri" => 0..=1,
        "count" | "id" | "boolean" | "not" | "lang" | "sum" | "floor" | "ceiling" | "round" => {
            1..=1
        }
        "starts-with" | "contains" | "substring-before" | "substring-after" => 2..=2,
        "substring" => 2..=3,
        "translate" => 3..=3,
        "concat" => 2..=usize::MAX,
        _ => return Err(XPathError::Unknown),
    };
    if !allowed.contains(&values.len()) {
        return Err(XPathError::Syntax);
    }
    // Без аргумента функция относится к текущему узлу.
    if values.is_empty() && *allowed.end() == 1 {
        values.push(Value::Nodes(vec![context.node]));
    }
    let text = |index: usize| {
        let value = values.get(index);
        value.map_or_else(String::new, |value| value.text(tree))
    };
    let number = |index: usize| {
        let value = values.get(index);
        value.map_or(f64::NAN, |value| value.number(tree))
    };
    let nodes = || match values.first() {
        Some(Value::Nodes(nodes)) => Ok(nodes),
        _ => Err(XPathError::Type),
    };
    let named = || -> Result<(String, String, String), XPathError> {
        let first = nodes()?.first();
        Ok(first.map_or_else(Default::default, |own| node::name(tree, *own)))
    };
    Ok(match name {
        "last" => Value::Number(context.size as f64),
        "position" => Value::Number(context.position as f64),
        "count" => Value::Number(nodes()?.len() as f64),
        // Без описания типов документа идентификаторов в нём нет.
        "id" => Value::Nodes(Vec::new()),
        "local-name" => Value::Text(named()?.1),
        "namespace-uri" => Value::Text(named()?.0),
        "name" => Value::Text(named()?.2),
        "string" => Value::Text(text(0)),
        "concat" => Value::Text((0..values.len()).map(text).collect()),
        "starts-with" => Value::Bool(text(0).starts_with(&text(1))),
        "contains" => Value::Bool(text(0).contains(&text(1))),
        "substring-before" => {
            let (whole, mark) = (text(0), text(1));
            let found = whole.split_once(&mark);
            Value::Text(found.map_or_else(String::new, |(before, _)| before.to_owned()))
        }
        "substring-after" => {
            let (whole, mark) = (text(0), text(1));
            let found = whole.split_once(&mark);
            Value::Text(found.map_or_else(String::new, |(_, after)| after.to_owned()))
        }
        "substring" => {
            let from = round(number(1));
            let to = match values.len() {
                3 => from + round(number(2)),
                _ => f64::INFINITY,
            };
            let whole = text(0);
            let symbols = whole.chars().zip(1u32..);
            let kept = symbols.filter(|(_, at)| f64::from(*at) >= from && f64::from(*at) < to);
            Value::Text(kept.map(|(symbol, _)| symbol).collect())
        }
        "string-length" => Value::Number(text(0).chars().count() as f64),
        "normalize-space" => {
            let whole = text(0);
            let words = whole.split([' ', '\t', '\r', '\n']);
            let words: Vec<&str> = words.filter(|word| !word.is_empty()).collect();
            Value::Text(words.join(" "))
        }
        "translate" => {
            let from: Vec<char> = text(1).chars().collect();
            let to: Vec<char> = text(2).chars().collect();
            let changed = text(0);
            let changed = changed.chars().filter_map(|symbol| {
                match from.iter().position(|own| *own == symbol) {
                    Some(at) => to.get(at).copied(),
                    None => Some(symbol),
                }
            });
            Value::Text(changed.collect())
        }
        "boolean" => Value::Bool(values[0].is_true()),
        "not" => Value::Bool(!values[0].is_true()),
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        "lang" => Value::Bool(is_language(evaluator, context, &text(0))),
        "number" => Value::Number(number(0)),
        "sum" => {
            let mut total = 0.0;
            for own in nodes()? {
                total += crate::value::number_of(&evaluator.text(*own)?);
            }
            Value::Number(total)
        }
        "floor" => Value::Number(number(0).floor()),
        "ceiling" => Value::Number(number(0).ceil()),
        _ => Value::Number(round(number(0))),
    })
}

/// Половина округляется вверх, в том числе у отрицательных чисел.
fn round(number: f64) -> f64 {
    match number.fract() == 0.0 {
        true => number,
        false => (number + 0.5).floor(),
    }
}

/// Язык задаёт ближайший `xml:lang`.
fn is_language(evaluator: &Evaluator<'_>, context: Context, wanted: &str) -> bool {
    use crate::node::Node;
    use crate::parse::Axis;
    let tree = evaluator.tree;
    let above = node::along(tree, Axis::AncestorOrSelf, context.node);
    let found = above.into_iter().find_map(|own| {
        let Node::Inside(id, 0) = own else {
            return None;
        };
        let attributes = tree.attributes(id).into_iter();
        let mut written = attributes
            .zip(1u32..)
            .map(|(_, index)| Node::Inside(id, index));
        written.find(|own| node::name(tree, *own).2 == "xml:lang")
    });
    let Some(found) = found.map(|own| node::text(tree, own).to_lowercase()) else {
        return false;
    };
    let wanted = wanted.to_lowercase();
    let rest = found.strip_prefix(&wanted);
    rest.is_some_and(|rest| rest.is_empty() || rest.starts_with('-'))
}
