//! Преобразования типов по правилам Excel.

use std::cmp::Ordering;
use std::sync::Arc;

use ro_i18n::Language;

use crate::syntax::FormulaLocale;
use crate::{ErrorKind, Rich, Value, datetime, general_text};

/// Число из скалярного значения. Текст разбирается как при вводе в ячейку.
pub fn to_number(value: &Value, language: Language) -> Result<f64, ErrorKind> {
    match value {
        Value::Number(number) => Ok(*number),
        Value::Bool(flag) => Ok(f64::from(u8::from(*flag))),
        Value::Blank | Value::Missing => Ok(0.0),
        Value::Text(text) => parse_number(text, language).ok_or(ErrorKind::Value),
        Value::Error(kind) => Err(*kind),
        Value::Array(array) => match array.cells().first() {
            Some(first) => to_number(first, language),
            None => Err(ErrorKind::Calc),
        },
        Value::Reference(_) => Err(ErrorKind::Value),
        Value::Rich(rich) => to_number(primitive(rich)?, language),
        Value::Lambda(_) => Err(ErrorKind::Calc),
    }
}

/// Обычное значение вместо дополненного. Сущность не превращается ни в число,
/// ни в текст: `"x"&A1` даёт #VALUE!.
fn primitive(rich: &Rich) -> Result<&Value, ErrorKind> {
    match rich.is_entity() {
        true => Err(ErrorKind::Value),
        false => Ok(rich.plain()),
    }
}

pub fn to_text(value: &Value, language: Language) -> Result<Arc<str>, ErrorKind> {
    match value {
        Value::Number(number) => Ok(Arc::from(localized_number(*number, language))),
        Value::Bool(flag) => Ok(Arc::from(language.boolean(*flag))),
        Value::Blank | Value::Missing => Ok(Arc::from("")),
        Value::Text(text) => Ok(Arc::clone(text)),
        Value::Error(kind) => Err(*kind),
        Value::Array(array) => match array.cells().first() {
            Some(first) => to_text(first, language),
            None => Err(ErrorKind::Calc),
        },
        Value::Reference(_) => Err(ErrorKind::Value),
        Value::Rich(rich) => to_text(primitive(rich)?, language),
        Value::Lambda(_) => Err(ErrorKind::Calc),
    }
}

pub fn to_bool(value: &Value, language: Language) -> Result<bool, ErrorKind> {
    match value {
        Value::Bool(flag) => Ok(*flag),
        Value::Number(number) => Ok(*number != 0.0),
        Value::Blank | Value::Missing => Ok(false),
        Value::Text(text) => parse_bool(text, language).ok_or(ErrorKind::Value),
        Value::Error(kind) => Err(*kind),
        Value::Array(array) => match array.cells().first() {
            Some(first) => to_bool(first, language),
            None => Err(ErrorKind::Calc),
        },
        Value::Reference(_) => Err(ErrorKind::Value),
        Value::Rich(rich) => to_bool(primitive(rich)?, language),
        Value::Lambda(_) => Err(ErrorKind::Calc),
    }
}

pub fn parse_bool(text: &str, language: Language) -> Option<bool> {
    let upper = text.trim().to_uppercase();
    [true, false]
        .into_iter()
        .find(|flag| upper == language.boolean(*flag) || upper == Language::English.boolean(*flag))
}

/// Текст числа в общем формате с десятичным знаком языка.
pub fn localized_number(number: f64, language: Language) -> String {
    let text = general_text(number);
    match language {
        Language::English => text,
        Language::Russian => text.replace('.', ","),
    }
}

/// Разбирает число, проценты, деньги, дату или время из текста.
pub fn parse_number(text: &str, language: Language) -> Option<f64> {
    let trimmed = text.trim_matches(|c: char| c.is_whitespace() || c == '\u{A0}');
    if trimmed.is_empty() {
        return None;
    }
    parse_plain(trimmed, language).or_else(|| datetime::parse(trimmed, language))
}

fn parse_plain(text: &str, language: Language) -> Option<f64> {
    let (body, negative) = match text
        .strip_prefix('(')
        .and_then(|rest| rest.strip_suffix(')'))
    {
        Some(inner) => (inner.trim(), true),
        None => (text, false),
    };
    let (body, scale) = match body.strip_suffix('%') {
        Some(inner) => (inner.trim_end(), 100.0),
        None => (body, 1.0),
    };
    let currency = language.pick("₽", "$");
    let (sign, body) = split_sign(body);
    let body = body.strip_prefix(currency).unwrap_or(body);
    let body = body.strip_suffix(currency).unwrap_or(body).trim();
    let (inner_sign, body) = split_sign(body);
    let decimal = language.decimal();
    let mut clean = String::with_capacity(body.len());
    let mut groups = false;
    let mut seen_point = false;
    let mut digits_after_group = 3;
    for (index, symbol) in body.char_indices() {
        let is_group = match language {
            Language::English => symbol == ',',
            Language::Russian => matches!(symbol, ' ' | '\u{A0}' | '\u{202F}'),
        };
        if is_group {
            // Разделитель разрядов стоит между цифрами и только в целой части.
            if seen_point || index == 0 || (groups && digits_after_group != 3) {
                return None;
            }
            groups = true;
            digits_after_group = 0;
        } else if symbol == decimal {
            if seen_point {
                return None;
            }
            seen_point = true;
            clean.push('.');
        } else if symbol.is_ascii_digit() {
            if !seen_point {
                digits_after_group += 1;
            }
            clean.push(symbol);
        } else if matches!(symbol, 'e' | 'E' | '+' | '-') {
            clean.push(symbol);
        } else {
            return None;
        }
    }
    if groups && digits_after_group != 3 {
        return None;
    }
    if !clean.starts_with(|c: char| c.is_ascii_digit() || c == '.')
        || !clean.contains(|c: char| c.is_ascii_digit())
    {
        return None;
    }
    let number: f64 = clean.parse().ok()?;
    let sign = sign * inner_sign * if negative { -1.0 } else { 1.0 };
    number.is_finite().then_some(sign * number / scale)
}

fn split_sign(text: &str) -> (f64, &str) {
    if let Some(rest) = text.strip_prefix(['-', '−']) {
        (-1.0, rest.trim_start())
    } else if let Some(rest) = text.strip_prefix('+') {
        (1.0, rest.trim_start())
    } else {
        (1.0, text)
    }
}

/// Строчные формы букв. Латиница и кириллица не ищутся в таблице Юникода:
/// сравнение идёт по каждой ячейке длинных столбцов.
fn lowered(text: &str) -> impl Iterator<Item = char> + '_ {
    text.chars().flat_map(|symbol| {
        let quick = match symbol {
            '\0'..='\x7f' => Some(symbol.to_ascii_lowercase()),
            'а'..='я' | 'ё' => Some(symbol),
            'А'..='Я' => char::from_u32(symbol as u32 + 32),
            'Ё' => Some('ё'),
            _ => None,
        };
        let slow = quick.is_none().then(|| symbol.to_lowercase());
        quick.into_iter().chain(slow.into_iter().flatten())
    })
}

/// Порядок текста без учёта регистра. Буква «ё» стоит рядом с «е».
pub fn compare_text(a: &str, b: &str) -> Ordering {
    if a == b {
        return Ordering::Equal;
    }
    let base = |symbol: char| if symbol == 'ё' { 'е' } else { symbol };
    let order = lowered(a).map(base).cmp(lowered(b).map(base));
    let exact = |symbol: char| (base(symbol), symbol == 'ё');
    order.then_with(|| lowered(a).map(exact).cmp(lowered(b).map(exact)))
}

pub fn same_text(a: &str, b: &str) -> bool {
    if a == b {
        return true;
    }
    // Только у заглавной сигмы строчная форма зависит от места в слове.
    match a.contains('Σ') || b.contains('Σ') {
        true => a.to_lowercase() == b.to_lowercase(),
        false => lowered(a).eq(lowered(b)),
    }
}

/// Excel сравнивает числа по 15 значащим цифрам.
pub fn same_number(a: f64, b: f64) -> bool {
    a == b || (a - b).abs() <= a.abs().max(b.abs()) * 5e-16 || round15(a) == round15(b)
}

pub(crate) fn round15(number: f64) -> f64 {
    format!("{number:.14e}").parse().unwrap_or(number)
}

/// Сравнение для операторов, сортировки и поиска: числа, текст, логические.
pub fn compare(a: &Value, b: &Value) -> Ordering {
    let rank = |value: &Value| match value {
        Value::Number(_) => 0,
        Value::Text(_) => 1,
        // Сущность не равна даже своему тексту.
        Value::Rich(_) => 2,
        Value::Bool(_) => 3,
        Value::Error(_) => 4,
        _ => 5,
    };
    match (a, b) {
        (Value::Rich(a), b) if !a.is_entity() => compare(a.plain(), b),
        (a, Value::Rich(b)) if !b.is_entity() => compare(a, b.plain()),
        (Value::Rich(a), Value::Rich(b)) => compare(a.plain(), b.plain()),
        (Value::Blank | Value::Missing, Value::Blank | Value::Missing) => Ordering::Equal,
        (Value::Blank | Value::Missing, other) => compare(&blank_like(other), other),
        (other, Value::Blank | Value::Missing) => compare(other, &blank_like(other)),
        (Value::Number(a), Value::Number(b)) => {
            if same_number(*a, *b) {
                Ordering::Equal
            } else {
                a.total_cmp(b)
            }
        }
        (Value::Text(a), Value::Text(b)) => {
            if same_text(a, b) {
                Ordering::Equal
            } else {
                compare_text(a, b)
            }
        }
        (Value::Bool(a), Value::Bool(b)) => a.cmp(b),
        (Value::Error(a), Value::Error(b)) => a.number().cmp(&b.number()),
        _ => rank(a).cmp(&rank(b)),
    }
}

fn blank_like(other: &Value) -> Value {
    match other {
        Value::Text(_) => Value::text(""),
        Value::Bool(_) => Value::Bool(false),
        _ => Value::Number(0.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Быстрое сравнение отвечает так же, как сравнение строчных копий.
    #[test]
    fn text_order_matches_lowercase_copies() {
        let words = [
            "", "a", "A", "Ab", "aB", "b", "Ёж", "ёж", "ЕЖ", "ель", "Я", "ß", "ẞ", "İ", "i", "ΑΣ",
            "ας", "ασ", "Σ", "Ж1", "ж1", "ж10", "é", "É", "漢", "ǅ", "ǆ",
        ];
        let key = |text: &str| -> Vec<(char, bool)> {
            let own = text.chars().flat_map(char::to_lowercase);
            own.map(|symbol| match symbol {
                'ё' => ('е', true),
                _ => (symbol, false),
            })
            .collect()
        };
        for a in words {
            for b in words {
                let same = a == b || a.to_lowercase() == b.to_lowercase();
                assert_eq!(same_text(a, b), same, "{a} {b}");
                let (x, y) = (key(a), key(b));
                let base = x.iter().map(|k| k.0).cmp(y.iter().map(|k| k.0));
                assert_eq!(compare_text(a, b), base.then_with(|| x.cmp(&y)), "{a} {b}");
            }
        }
    }

    #[test]
    fn parses_localized_numbers() {
        let en = |text: &str| parse_number(text, Language::English);
        let ru = |text: &str| parse_number(text, Language::Russian);
        assert_eq!(en("1,234.5"), Some(1234.5));
        assert_eq!(ru("1 234,5"), Some(1234.5));
        assert_eq!(en("12.5%"), Some(0.125));
        assert_eq!(en("($3.00)"), Some(-3.0));
        assert_eq!(ru("-7 ₽"), Some(-7.0));
        assert_eq!(en("1e3"), Some(1000.0));
        for bad in ["", "abc", "1,23,4", "1.2.3", "--", "e5", "1,2345"] {
            assert_eq!(en(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn compares_like_excel() {
        assert!(same_number(0.1 + 0.2, 0.3));
        assert!(!same_number(1.0, 1.000_000_000_01));
        assert_eq!(
            compare(&Value::from(9.0), &Value::from("1")),
            Ordering::Less
        );
        assert_eq!(
            compare(&Value::from("a"), &Value::from("A")),
            Ordering::Equal
        );
        assert_eq!(compare(&Value::Blank, &Value::from("")), Ordering::Equal);
        assert_eq!(
            compare(&Value::Bool(false), &Value::from("я")),
            Ordering::Greater
        );
        assert_eq!(
            compare_text("ёлка", "ель"),
            Ordering::Less.min(compare_text("елка", "ель"))
        );
        assert_eq!(compare_text("ёж", "жук"), Ordering::Less);
    }
}
