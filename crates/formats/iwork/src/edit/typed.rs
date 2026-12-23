//! Значение ячейки из текста, который набрали в таблице документа или слайда.

use super::text;
use crate::table::{Content, Entered as Value};

/// Число так, как его пишут люди: с пробелами между разрядами, запятой,
/// процентом или знаком валюты.
fn number(own: &str) -> Option<f64> {
    let is_mark = |own: char| own.is_whitespace() || matches!(own, '$' | '€' | '£' | '₽' | '¥');
    let own = own.trim_matches(is_mark);
    let (own, scale) = match own.strip_suffix('%') {
        Some(own) => (own.trim_end(), 100.0),
        None => (own, 1.0),
    };
    let mut digits: String = own.chars().filter(|own| !own.is_whitespace()).collect();
    digits = match digits.contains('.') {
        true => digits.replace(',', ""),
        false => digits.replace(',', "."),
    };
    let plain = digits.trim_start_matches(['-', '+']);
    // Код вроде 007 — не число.
    let is_code = plain.len() > 1 && plain.starts_with('0') && !plain.starts_with("0.");
    let is_number = plain.starts_with(|own: char| own.is_ascii_digit())
        && plain.chars().all(|own| own.is_ascii_digit() || own == '.');
    let value: f64 = digits.parse().ok().filter(|_| is_number && !is_code)?;
    Some(value / scale)
}

/// Тип остаётся прежним, пока новый текст это позволяет.
pub fn value(own: &str, before: Content) -> Value {
    match before {
        Content::Number(_) | Content::Blank | Content::Error => {
            number(own).map_or_else(|| text(own), Value::Number)
        }
        Content::Bool(_) => match own.trim().to_uppercase().as_str() {
            "TRUE" | "ИСТИНА" => Value::Bool(true),
            "FALSE" | "ЛОЖЬ" => Value::Bool(false),
            _ => text(own),
        },
        _ => text(own),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_recognised_as_people_write_them() {
        assert_eq!(number("1 234,5"), Some(1234.5));
        assert_eq!(number("$1,234.50"), Some(1234.5));
        assert_eq!(number("-12,5 %"), Some(-0.125));
        for own in ["007", "1.2.3", "12 шт.", "inf", ""] {
            assert_eq!(number(own), None, "{own}");
        }
        assert_eq!(value("5", Content::Text(1)), text("5"));
        assert_eq!(value("", Content::Number(1.0)), Value::Blank);
    }
}
