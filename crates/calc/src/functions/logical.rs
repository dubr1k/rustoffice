//! Логические функции. Ветвления вычисляет сам вычислитель.

use super::Row;
use crate::coerce;
use crate::eval::Call;
use crate::value::{ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[
    ("TRUE", "", |_| Ok(Value::Bool(true))),
    ("FALSE", "", |_| Ok(Value::Bool(false))),
    ("NOT", "s", |c| Ok(Value::Bool(!c.bool(0)?))),
    ("AND", "r+", |c| {
        let flags = flags(c)?;
        Ok(Value::Bool(flags.iter().all(|flag| *flag)))
    }),
    ("OR", "r+", |c| {
        let flags = flags(c)?;
        Ok(Value::Bool(flags.iter().any(|flag| *flag)))
    }),
    ("XOR", "r+", |c| {
        let flags = flags(c)?;
        Ok(Value::Bool(
            flags.iter().filter(|flag| **flag).count() % 2 == 1,
        ))
    }),
    ("ISOMITTED", "r", |c| Ok(Value::Bool(c.is_missing(0)))),
];

/// Логические значения аргументов. Текст и пустые ячейки диапазонов пропускаются.
fn flags(call: &mut Call<'_, '_>) -> Result<Vec<bool>, ErrorKind> {
    let language = call.language();
    let mut output = Vec::new();
    for index in 0..call.len() {
        call.visit(index, |value, direct| {
            match value {
                Value::Bool(flag) => output.push(*flag),
                Value::Number(number) => output.push(*number != 0.0),
                Value::Error(kind) => return Err(*kind),
                Value::Text(_) if direct => output.push(coerce::to_bool(value, language)?),
                // Пустое значение самого аргумента, а не ячейки диапазона.
                Value::Blank if direct => output.push(false),
                Value::Missing => output.push(false),
                _ => {}
            }
            Ok(())
        })?;
    }
    if output.is_empty() {
        return Err(ErrorKind::Value);
    }
    Ok(output)
}
