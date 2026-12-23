//! Оценка ширины формулы: по ней раздаются столбцы.

use ro_equations::{Equation, Node, Row};

/// Примерная ширина формулы в знаках.
pub(crate) fn measure(equation: &Equation) -> f32 {
    row(equation.row())
}

fn row(own: &Row) -> f32 {
    own.nodes().iter().map(node).sum()
}

fn node(own: &Node) -> f32 {
    let option = |own: &Option<Row>| own.as_ref().map_or(0.0, row);
    match own {
        Node::Text { text, .. } => {
            let signs = text.chars().map(|symbol| match symbol {
                '\u{2003}' => 2.0,
                symbol if symbol.is_alphanumeric() => 1.0,
                ' ' | '.' | ',' | '\'' | '′' | '&' => 0.5,
                _ => 1.6,
            });
            signs.sum()
        }
        Node::Fraction { top, bottom } => row(top).max(row(bottom)) + 0.5,
        Node::Script { base, sub, sup } => row(base) + option(sub).max(option(sup)) * 0.7,
        Node::Root { body, .. } => row(body) + 1.5,
        Node::Operator { sub, sup, body, .. } => {
            1.8_f32.max(option(sub).max(option(sup)) * 0.7) + row(body)
        }
        Node::Fence { parts, .. } => parts.iter().map(row).sum::<f32>() + 1.5,
        Node::Matrix(rows) => {
            let columns = rows.first().map_or(0, Vec::len);
            let widest = |column: usize| {
                let cells = rows.iter().filter_map(|cells| cells.get(column));
                cells.map(row).fold(0.0, f32::max) + 1.5
            };
            (0..columns).map(widest).sum()
        }
        Node::Lines(rows) => rows.iter().map(row).fold(0.0, f32::max),
        Node::Function {
            name,
            low,
            high,
            body,
        } => name.chars().count() as f32 + option(low).max(option(high)) * 0.7 + row(body),
        Node::Accent { body, .. } | Node::Bar { body, .. } => row(body),
    }
}
