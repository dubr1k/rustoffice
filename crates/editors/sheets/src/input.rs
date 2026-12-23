//! Разбор того, что пользователь набрал в ячейке.

use ro_calc::syntax::FormulaLocale as _;
use ro_calc::{ErrorKind, Value, coerce, datetime};
use ro_i18n::Language;

use crate::NumberFormat;

/// Содержимое и формат, который Excel назначает ячейке без собственного формата.
#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    Empty,
    Value {
        value: Value,
        format: Option<&'static str>,
    },
    /// Текст формулы вместе со знаком равенства.
    Formula(String),
}

/// `today` — текущая дата, к ней относится дата без года.
pub fn parse_entry(text: &str, language: Language, today: f64) -> Entry {
    if text.is_empty() {
        return Entry::Empty;
    }
    let plain = |value| Entry::Value {
        value,
        format: None,
    };
    // Апостроф отменяет любое распознавание.
    if let Some(literal) = text.strip_prefix('\'') {
        return plain(Value::text(literal));
    }
    if text.len() > 1 && text.starts_with('=') {
        return Entry::Formula(text.to_owned());
    }
    let trimmed = text.trim();
    if let Some(flag) = coerce::parse_bool(trimmed, language) {
        return plain(Value::Bool(flag));
    }
    let error = ErrorKind::ALL
        .into_iter()
        .find(|kind| kind.code() == trimmed || language.error(*kind) == trimmed);
    if let Some(kind) = error {
        return plain(Value::Error(kind));
    }
    let year = datetime::from_serial(today).map(|date| date.year);
    if let Some(serial) = datetime::parse_in_year(trimmed, language, year) {
        let format = match (serial >= 1.0, serial.fract() != 0.0) {
            (true, true) => NumberFormat::DATE_TIME,
            (true, false) => NumberFormat::DATE,
            (false, _) => NumberFormat::TIME,
        };
        return Entry::Value {
            value: Value::Number(serial),
            format: Some(format),
        };
    }
    if let Some(number) = coerce::parse_number(trimmed, language) {
        return Entry::Value {
            value: Value::Number(number),
            format: number_format(trimmed, language),
        };
    }
    plain(Value::text(text))
}

fn number_format(text: &str, language: Language) -> Option<&'static str> {
    let decimals = text.contains(language.decimal());
    if text.ends_with('%') {
        return Some(if decimals { "0.00%" } else { "0%" });
    }
    if text.contains('$') {
        return Some(if decimals { "$#,##0.00" } else { "$#,##0" });
    }
    if text.contains('₽') {
        return Some(if decimals {
            "#,##0.00 \"₽\""
        } else {
            "#,##0 \"₽\""
        });
    }
    let grouped = match language {
        Language::English => text.contains(','),
        Language::Russian => text.contains([' ', '\u{A0}', '\u{202F}']),
    };
    if grouped {
        return Some(if decimals { "#,##0.00" } else { "#,##0" });
    }
    text.contains(['e', 'E']).then_some("0.00E+00")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognizes_what_user_typed() {
        let today = 46_375.0;
        let number = |text: &str, language| match parse_entry(text, language, today) {
            Entry::Value {
                value: Value::Number(number),
                format,
            } => (number, format.unwrap_or("")),
            other => panic!("{text}: {other:?}"),
        };
        let (ru, en) = (Language::Russian, Language::English);
        assert_eq!(number("12,5", ru), (12.5, ""));
        assert_eq!(number("12.5", en), (12.5, ""));
        assert_eq!(number("5%", ru), (0.05, "0%"));
        assert_eq!(number("1 234,50", ru), (1234.5, "#,##0.00"));
        assert_eq!(number("$1,000", en), (1000.0, "$#,##0"));
        assert_eq!(number("19.12.2026", ru), (46_375.0, "m/d/yyyy"));
        assert_eq!(number("12/19/2026", en), (46_375.0, "m/d/yyyy"));
        assert_eq!(number("5 янв", ru).0, 46_027.0);
        assert_eq!(number("6:00", en), (0.25, "h:mm:ss"));
        let text = |text: &str, language| match parse_entry(text, language, today) {
            Entry::Value {
                value: Value::Text(text),
                format: None,
            } => text.to_string(),
            other => panic!("{text}: {other:?}"),
        };
        assert_eq!(text("'007", ru), "007");
        assert_eq!(text("12.5.1", en), "12.5.1");
        assert_eq!(text("итог", ru), "итог");
        assert_eq!(text("=", ru), "=");
        assert_eq!(parse_entry("=A1", ru, today), Entry::Formula("=A1".into()));
        assert_eq!(parse_entry("", ru, today), Entry::Empty);
        let special = |text, language| match parse_entry(text, language, today) {
            Entry::Value { value, .. } => value,
            other => panic!("{other:?}"),
        };
        assert_eq!(special("истина", ru), Value::Bool(true));
        assert_eq!(special("#Н/Д", ru), Value::Error(ErrorKind::Na));
    }
}
