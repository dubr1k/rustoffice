//! Сравнение значений.

use std::cmp::Ordering;

use super::Value;
use super::arithmetic::Rules;
use crate::fault::Fault;

/// `Option Compare`: по кодам букв или без различия регистра.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Order {
    Binary,
    Text,
}

impl Order {
    pub(crate) fn compare(self, left: &str, right: &str) -> Ordering {
        match self {
            Self::Binary => left.cmp(right),
            Self::Text => {
                let (left, right) = (folded(left), folded(right));
                left.cmp(right)
            }
        }
    }
}

fn folded(text: &str) -> impl Iterator<Item = char> {
    text.chars().flat_map(char::to_lowercase)
}

/// Порядок двух значений. `Null` сюда не попадает.
pub(super) fn compare(left: &Value, right: &Value, rules: Rules) -> Result<Ordering, Fault> {
    let locale = rules.locale;
    match (left, right) {
        (Value::Text(one), Value::Text(two)) => return Ok(rules.order.compare(one, two)),
        (Value::Text(one), Value::Empty) => return Ok(rules.order.compare(one, "")),
        (Value::Empty, Value::Text(two)) => return Ok(rules.order.compare("", two)),
        (Value::Error(one), Value::Error(two)) => return Ok(one.cmp(two)),
        // Число и текст, который числом не читается: число меньше.
        (Value::Text(_), other) if is_plain(other) && left.number_in(locale).is_err() => {
            return Ok(Ordering::Greater);
        }
        (other, Value::Text(_)) if is_plain(other) && right.number_in(locale).is_err() => {
            return Ok(Ordering::Less);
        }
        _ => {}
    }
    if let (Value::Huge(_) | Value::Long(_), Value::Huge(_) | Value::Long(_)) = (left, right) {
        return Ok(left.whole()?.cmp(&right.whole()?));
    }
    let (one, two) = (left.number_in(locale)?, right.number_in(locale)?);
    // Одинарная точность сравнивается с двойной по её же цифрам.
    if matches!((left, right), (Value::Single(_), Value::Single(_))) {
        return Ok((one as f32).total_cmp(&(two as f32)));
    }
    Ok(one.partial_cmp(&two).unwrap_or(Ordering::Equal))
}

fn is_plain(value: &Value) -> bool {
    !matches!(
        value,
        Value::Object(_) | Value::Array(_) | Value::Record(_) | Value::Error(_) | Value::Missing
    )
}
