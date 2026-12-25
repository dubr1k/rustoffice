//! Числовые литералы из PDF. Ввод ячейки здесь намеренно не вызывается:
//! знаки формул, даты, коды и неоднозначная пунктуация остаются текстом.

use std::collections::BTreeMap;

use ro_calc::CellKey;
use ro_sheets::{NumberFormat, Operation, StyleId, Workbook};

#[derive(Debug, Clone, Copy)]
pub(super) struct Number {
    pub value: f64,
    decimals: usize,
    grouped: bool,
}

pub(super) fn parse(text: &str) -> Option<Number> {
    if text.is_empty() || text.len() > 64 {
        return None;
    }
    let digits = text.strip_prefix(['-', '−']).unwrap_or(text);
    let negative = digits.len() < text.len();
    let normalized = digits.replace(['\u{a0}', '\u{202f}', '\u{2009}'], " ");
    let mut whole = normalized.as_str();
    let mut fraction = "";
    if let Some((at, mark)) = whole.rmatch_indices([',', '.']).next() {
        let before = &whole[..at];
        let after = &whole[at + 1..];
        if !before.contains(mark) {
            // 1,234 может быть и 1234, и 1.234. Язык окна не доказывает
            // язык файла. Один разделитель решает только при ясном контексте.
            if after.is_empty()
                || !after.bytes().all(|c| c.is_ascii_digit())
                || (after.len() == 3 && before.len() <= 3 && before != "0")
            {
                return None;
            }
            whole = before;
            fraction = after;
        }
    }
    let separator = whole.chars().find(|c| !c.is_ascii_digit());
    let integer = if let Some(mark) = separator {
        if !matches!(mark, ',' | '.' | ' ' | '\'' | '’') {
            return None;
        }
        let mut groups = whole.split(mark);
        let first = groups.next()?;
        if !(1..=3).contains(&first.len()) || groups.any(|group| group.len() != 3) {
            return None;
        }
        whole.replace(mark, "")
    } else {
        whole.to_owned()
    };
    if integer.is_empty()
        || !integer.bytes().all(|c| c.is_ascii_digit())
        || (integer.len() > 1 && integer.starts_with('0'))
        || integer.len() + fraction.len() > 15
    {
        return None;
    }
    let literal = if fraction.is_empty() {
        integer
    } else {
        format!("{integer}.{fraction}")
    };
    let value = literal.parse::<f64>().ok()?;
    if !value.is_finite() || (negative && value == 0.) {
        return None;
    }
    Some(Number {
        value: if negative { -value } else { value },
        decimals: fraction.len(),
        grouped: separator.is_some(),
    })
}

#[derive(Default)]
pub(super) struct Styles(BTreeMap<(usize, bool), StyleId>);

impl Styles {
    // Одинаковое число десятичных знаков использует один формат на всю книгу.
    pub(super) fn apply(
        &mut self,
        book: &Workbook,
        key: CellKey,
        number: Number,
        operations: &mut Vec<Operation>,
    ) {
        let pattern = (number.decimals, number.grouped);
        let style = if let Some(id) = self.0.get(&pattern) {
            *id
        } else {
            let mut code = if number.grouped { "#,##0" } else { "0" }.to_owned();
            if number.decimals > 0 {
                code.push('.');
                code.push_str(&"0".repeat(number.decimals));
            }
            let mut format = book.format(key).clone();
            format.origin = format.origin.or(Some(book.style(key)));
            format.number = NumberFormat::new(&code);
            let id = match book.formats.iter().position(|known| *known == format) {
                Some(index) => StyleId(index as u32),
                None => {
                    let added = operations
                        .iter()
                        .filter(|op| matches!(op, Operation::AddFormat { .. }))
                        .count();
                    let at = StyleId((book.formats.len() + added) as u32);
                    operations.push(Operation::AddFormat {
                        at,
                        format: Box::new(format),
                    });
                    at
                }
            };
            self.0.insert(pattern, id);
            id
        };
        operations.push(Operation::SetStyle {
            key,
            style: Some(style),
        });
    }
}
