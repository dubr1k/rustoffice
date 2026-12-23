//! Условия сборки: `#Const` и `#If`. Отброшенные строки заменяются пустыми,
//! чтобы номера строк не сдвигались.

use std::collections::HashMap;

use super::parser::{Parser, Problem};
use super::{Binary, Expr, Unary};

/// Постоянные, с которыми собирает современный Office для Windows.
const KNOWN: [(&str, i64); 6] = [
    ("vba7", -1),
    ("vba6", -1),
    ("win64", -1),
    ("win32", -1),
    ("win16", 0),
    ("mac", 0),
];

/// Оставляет выбранные ветви. `constants` — постоянные проекта вида
/// `DEBUG = 1 : TRACE = 0`.
pub fn choose(text: &str, constants: &str) -> Result<String, Problem> {
    let mut known: HashMap<String, i64> = KNOWN
        .iter()
        .map(|(name, value)| ((*name).to_owned(), *value))
        .collect();
    for pair in constants.split(':') {
        if let Some((name, value)) = pair.split_once('=') {
            let value = value.trim().parse().unwrap_or_default();
            known.insert(name.trim().to_lowercase(), value);
        }
    }
    if !text.contains('#') {
        return Ok(text.to_owned());
    }
    let mut output = String::with_capacity(text.len());
    // Для каждого вложенного условия: видна ли ветвь и была ли уже выбрана.
    let mut stack: Vec<(bool, bool)> = Vec::new();
    for (index, line) in text.split_inclusive('\n').enumerate() {
        let is_shown = stack.iter().all(|(is_shown, _)| *is_shown);
        let Some((word, rest)) = directive(line) else {
            if is_shown {
                output.push_str(line);
            } else if line.ends_with('\n') {
                output.push('\n');
            }
            continue;
        };
        if line.ends_with('\n') {
            output.push('\n');
        }
        let number = index + 1;
        let is_true = |rest: &str| {
            let (rest, _) = split_word(rest, "then").unwrap_or((rest, ""));
            value(rest, &known, number).map(|value| value != 0)
        };
        match word.as_str() {
            "if" => {
                let is_on = is_shown && is_true(rest)?;
                stack.push((is_on, is_on));
            }
            "elseif" => {
                let outer = stack.len().saturating_sub(1);
                let is_outer = stack[..outer].iter().all(|(is_shown, _)| *is_shown);
                let last = stack
                    .last_mut()
                    .ok_or_else(|| Problem::unexpected(number))?;
                let is_on = is_outer && !last.1 && is_true(rest)?;
                *last = (is_on, last.1 || is_on);
            }
            "else" => {
                let last = stack
                    .last_mut()
                    .ok_or_else(|| Problem::unexpected(number))?;
                *last = (!last.1, true);
            }
            "end" => {
                stack.pop().ok_or_else(|| Problem::unexpected(number))?;
            }
            _ => {
                if is_shown && let Some((name, rest)) = rest.split_once('=') {
                    let value = value(rest, &known, number)?;
                    known.insert(name.trim().to_lowercase(), value);
                }
            }
        }
    }
    Ok(output)
}

/// Слово после решётки в начале строки и остаток.
fn directive(line: &str) -> Option<(String, &str)> {
    let rest = line.trim().strip_prefix('#')?.trim_start();
    let end = rest
        .find(|c: char| !c.is_alphabetic())
        .unwrap_or(rest.len());
    let word = rest[..end].to_lowercase();
    let is_known = ["if", "elseif", "else", "end", "const"].contains(&&*word);
    is_known.then(|| (word, &rest[end..]))
}

fn split_word<'a>(text: &'a str, word: &str) -> Option<(&'a str, &'a str)> {
    let at = text.to_ascii_lowercase().rfind(word)?;
    Some((&text[..at], &text[at + word.len()..]))
}

fn value(text: &str, known: &HashMap<String, i64>, line: usize) -> Result<i64, Problem> {
    let text = text.split('\'').next().unwrap_or_default();
    let mut parser = Parser::new(text);
    let expr = parser.expression().map_err(|own| own.at(line))?;
    compute(&expr, known).ok_or_else(|| Problem::unexpected(line))
}

fn compute(expr: &Expr, known: &HashMap<String, i64>) -> Option<i64> {
    let truth = |value: bool| -i64::from(value);
    Some(match expr {
        Expr::Whole(value, _) => *value,
        Expr::True => -1,
        Expr::False | Expr::Empty => 0,
        // Незнакомая постоянная равна нулю.
        Expr::Name(name) => known.get(&**name).copied().unwrap_or_default(),
        Expr::Group(inner) => compute(inner, known)?,
        Expr::Unary(Unary::Minus, inner) => compute(inner, known)?.checked_neg()?,
        Expr::Unary(Unary::Not, inner) => !compute(inner, known)?,
        Expr::Binary(kind, left, right) => {
            let (left, right) = (compute(left, known)?, compute(right, known)?);
            match kind {
                Binary::And => left & right,
                Binary::Or => left | right,
                Binary::Xor => left ^ right,
                Binary::Equal => truth(left == right),
                Binary::NotEqual => truth(left != right),
                Binary::Less => truth(left < right),
                Binary::LessEqual => truth(left <= right),
                Binary::Greater => truth(left > right),
                Binary::GreaterEqual => truth(left >= right),
                Binary::Add => left.checked_add(right)?,
                Binary::Subtract => left.checked_sub(right)?,
                Binary::Multiply => left.checked_mul(right)?,
                _ => return None,
            }
        }
        _ => return None,
    })
}
