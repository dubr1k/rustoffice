//! Проверка вводимых данных.

use ro_calc::Cell;
use ro_codecs::bytes::Bytes;
use ro_sheets::{Comparison, Criterion, Message, Quantity, Severity, Validation};

use super::globals::Globals;
use super::rules::origin;
use super::sheet::areas;
use crate::text;

/// Пустая строка записана одним нулевым знаком.
fn message(input: &mut Bytes) -> Option<String> {
    let text = text::long(input)?;
    Some(if text == "\0" { String::new() } else { text })
}

pub(super) fn read(mut input: Bytes, globals: &Globals) -> Option<Validation> {
    let flags = input.u32()?;
    let on = |bit: u32| flags >> bit & 1 != 0;
    let prompt = message(&mut input)?;
    let alert = message(&mut input)?;
    let (prompt_text, alert_text) = (message(&mut input)?, message(&mut input)?);
    let mut formulas = Vec::new();
    for _ in 0..2 {
        let size = usize::from(input.u16()?);
        input.skip(2)?;
        formulas.push(input.take(size)?);
    }
    let ranges = areas(&mut input)?;
    let base = origin(&ranges);
    let formula = |at: usize, base: Cell| {
        let tokens = *formulas.get(at)?;
        if tokens.is_empty() {
            return None;
        }
        globals.links.tokens(tokens, &[], base, false).text()
    };
    let comparison = match flags >> 20 & 15 {
        1 => Comparison::NotBetween,
        2 => Comparison::Equal,
        3 => Comparison::NotEqual,
        4 => Comparison::Greater,
        5 => Comparison::Less,
        6 => Comparison::GreaterOrEqual,
        7 => Comparison::LessOrEqual,
        _ => Comparison::Between,
    };
    let limits = |quantity: Quantity| {
        Some(Criterion::Limits {
            quantity,
            comparison,
            first: formula(0, base)?,
            second: match comparison.is_pair() {
                true => Some(formula(1, base)?),
                false => None,
            },
        })
    };
    let criterion = match flags & 15 {
        0 => Criterion::Any,
        1 => limits(Quantity::Whole)?,
        2 => limits(Quantity::Decimal)?,
        3 => Criterion::List {
            // Перечень хранится строкой, где пункты разделяет нулевой знак.
            source: formula(0, base)?.replace('\0', ","),
            has_arrow: !on(9),
        },
        4 => limits(Quantity::Date)?,
        5 => limits(Quantity::Time)?,
        6 => limits(Quantity::Length)?,
        7 => Criterion::Formula(formula(0, base)?),
        _ => return None,
    };
    let mut rule = Validation::new(ranges, criterion);
    rule.severity = match flags >> 4 & 7 {
        1 => Severity::Warning,
        2 => Severity::Information,
        _ => Severity::Stop,
    };
    rule.skips_blank = on(8);
    rule.shows_prompt = on(18);
    rule.shows_alert = on(19);
    rule.prompt = Message {
        title: prompt,
        text: prompt_text,
    };
    rule.alert = Message {
        title: alert,
        text: alert_text,
    };
    Some(rule)
}
