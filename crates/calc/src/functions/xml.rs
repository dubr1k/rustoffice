//! ФИЛЬТР.XML: выборка из XML выражением XPath.

use ro_xpath::{Selected, select};

use super::Row;
use crate::value::{Array, ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[("FILTERXML", "ss", |c| {
    let (xml, path) = (c.text(0)?, c.text(1)?);
    let found = select(&xml, &path).map_err(|_| ErrorKind::Value)?;
    Ok(match found {
        Selected::Nodes(texts) if texts.is_empty() => return Err(ErrorKind::Value),
        Selected::Nodes(mut texts) if texts.len() == 1 => value(texts.remove(0)),
        Selected::Nodes(texts) => {
            Value::array(Array::column(texts.into_iter().map(value).collect()))
        }
        Selected::Text(text) => value(text),
        Selected::Number(number) => Value::number(number),
        Selected::Bool(flag) => Value::Bool(flag),
    })
})];

/// Excel сам превращает найденные числа в числа: `<n>007</n>` даёт 7. Знак
/// дроби в XML не зависит от языка.
fn value(text: String) -> Value {
    let plain = text.trim();
    let has_digits =
        plain.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '-' | '+' | '.'));
    match plain.parse::<f64>() {
        Ok(number) if has_digits && number.is_finite() => Value::number(number),
        _ => Value::from(text),
    }
}
