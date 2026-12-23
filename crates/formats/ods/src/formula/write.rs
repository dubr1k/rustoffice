//! Формула Excel в записи OpenFormula.

use ro_calc::Value;
use ro_calc::syntax::{BinaryOp, Expr, PrintStyle, UnaryOp, print};
use ro_i18n::Language;

use super::{address, names};

/// Запись без знака равенства. `None` — в OpenFormula такого нет.
pub(super) fn expr(expr: &Expr) -> Option<String> {
    let mut output = String::new();
    put(expr, &mut output)?;
    Some(output)
}

fn put(expr: &Expr, output: &mut String) -> Option<()> {
    match expr {
        Expr::Number(_) | Expr::Text(_) | Expr::Error(_) => {
            // Числа, строки и ошибки записываются одинаково.
            *output += &print(expr, PrintStyle::display(Language::English));
        }
        Expr::Bool(value) => *output += if *value { "TRUE()" } else { "FALSE()" },
        Expr::Missing => {}
        Expr::Array(array) => {
            output.push('{');
            for (index, cell) in array.cells.iter().enumerate() {
                if index > 0 {
                    output.push(if index % array.columns == 0 { '|' } else { ';' });
                }
                constant(cell, output)?;
            }
            output.push('}');
        }
        Expr::Reference(reference) => {
            *output += &format!("[{}]", address::reference(reference)?);
        }
        Expr::BrokenReference(None) => *output += "[.#REF!]",
        Expr::Name { sheets: None, name } => *output += name,
        Expr::Unary(op, inner) => {
            output.push(match op {
                UnaryOp::Plus => '+',
                UnaryOp::Minus => '-',
            });
            put(inner, output)?;
        }
        Expr::Percent(inner) => {
            put(inner, output)?;
            output.push('%');
        }
        Expr::Binary(op, left, right) => {
            put(left, output)?;
            *output += match op {
                BinaryOp::Add => "+",
                BinaryOp::Subtract => "-",
                BinaryOp::Multiply => "*",
                BinaryOp::Divide => "/",
                BinaryOp::Power => "^",
                BinaryOp::Concat => "&",
                BinaryOp::Equal => "=",
                BinaryOp::NotEqual => "<>",
                BinaryOp::Less => "<",
                BinaryOp::LessEqual => "<=",
                BinaryOp::Greater => ">",
                BinaryOp::GreaterEqual => ">=",
                BinaryOp::Range => ":",
                BinaryOp::Intersection => "!",
                BinaryOp::Union => "~",
            };
            put(right, output)?;
        }
        Expr::Call(name, arguments) => {
            // Параметры LET и LAMBDA программы записывают по-разному.
            if matches!(name.as_str(), "LET" | "LAMBDA" | "FIELDVALUE") {
                return None;
            }
            *output += &names::to_open(name);
            output.push('(');
            for (index, argument) in arguments.iter().enumerate() {
                if index > 0 {
                    output.push(';');
                }
                put(argument, output)?;
            }
            output.push(')');
        }
        Expr::Paren(inner) => {
            output.push('(');
            put(inner, output)?;
            output.push(')');
        }
        // Обычная ячейка OpenDocument и так сводит диапазон к одному значению.
        Expr::Implicit(inner) => put(inner, output)?,
        Expr::BrokenReference(Some(_))
        | Expr::Name { .. }
        | Expr::Function(_)
        | Expr::Structured(_)
        | Expr::Invoke(..)
        | Expr::Spill(_)
        | Expr::Unparsed(_) => return None,
    }
    Some(())
}

fn constant(value: &Value, output: &mut String) -> Option<()> {
    let expr = match value {
        Value::Number(number) => Expr::Number(*number),
        Value::Text(text) => Expr::Text(text.to_string()),
        Value::Bool(value) => Expr::Bool(*value),
        Value::Error(kind) => Expr::Error(*kind),
        _ => return None,
    };
    put(&expr, output)
}
