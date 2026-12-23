//! ЧЗНАЧ с явными разделителями и запасным разбором даты.

use super::{Call, ErrorKind, Output, Value};
use crate::datetime;
use crate::syntax::FormulaLocale;

pub(super) fn calculate(call: &mut Call<'_, '_>) -> Output {
    let text = call.text(0)?;
    let language = call.language();
    let first = |text: &str| text.chars().next().ok_or(ErrorKind::Value);
    let decimal = if call.is_missing(1) {
        language.decimal()
    } else {
        first(&call.text(1)?)?
    };
    let group = if call.is_missing(2) {
        language.pick('\u{A0}', ',')
    } else {
        first(&call.text(2)?)?
    };
    if decimal == group {
        return Err(ErrorKind::Value);
    }
    let compact: String = text.chars().filter(|c| !c.is_whitespace()).collect();
    let body = compact.trim_end_matches('%');
    let percents = (compact.len() - body.len()) as i32;
    let book = &call.evaluator.book;
    let number = decimal_value(body, decimal, group)
        .or_else(|| {
            // Явный десятичный разделитель или разделитель разрядов имеет
            // приоритет. Например, точка в «3.5%» может обозначать и дату.
            if !book.environment.platform.russian_mac(language) || body.contains([decimal, group]) {
                return None;
            }
            datetime::mac::russian_serial(body, book.environment.now, book.settings.date_1904)
        })
        .ok_or(ErrorKind::Value)?;
    Ok(Value::number(number / 100f64.powi(percents)))
}

fn decimal_value(text: &str, decimal: char, group: char) -> Option<f64> {
    let mut clean = String::with_capacity(text.len());
    for symbol in text.chars() {
        if symbol == decimal {
            if clean.contains('.') {
                return None;
            }
            clean.push('.');
        } else if symbol == group {
            if clean.contains('.') {
                return None;
            }
        } else if symbol.is_ascii_digit() || matches!(symbol, '+' | '-' | 'e' | 'E') {
            clean.push(symbol);
        } else {
            return None;
        }
    }
    if clean.is_empty() {
        return Some(0.0);
    }
    clean.parse().ok()
}
