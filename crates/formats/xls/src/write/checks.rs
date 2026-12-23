//! Проверка вводимых данных.

use ro_codecs::bytes::Put;
use ro_ptg::Kind;
use ro_sheets::{Comparison, Criterion, Quantity, Severity, Validation};

use super::loss::{Loss, Losses};
use super::names::Links;
use super::prepare::clipped;
use super::stream::Stream;
use super::{ranges, text};
use crate::ids;

pub fn put(rules: &[Validation], links: &mut Links, losses: &mut Losses, output: &mut Stream) {
    let mut done = Vec::new();
    for rule in rules {
        match data(rule, links) {
            Some(data) => done.push(data),
            None => losses.add(Loss::Validation),
        }
    }
    if done.is_empty() {
        return;
    }
    let mut head = vec![0; 10];
    // Кнопка списка сейчас не показана.
    head.put_i32(-1);
    head.put_u32(done.len() as u32);
    output.put(ids::VALIDATIONS, &head);
    for data in done {
        output.put(ids::VALIDATION, &data);
    }
}

fn message(own: &str, limit: usize, output: &mut Vec<u8>) {
    // Пустая строка записывается одним нулевым знаком.
    let own = if own.is_empty() { "\0" } else { own };
    text::long(own, limit, output);
}

fn sign(comparison: Comparison) -> u32 {
    match comparison {
        Comparison::Between => 0,
        Comparison::NotBetween => 1,
        Comparison::Equal => 2,
        Comparison::NotEqual => 3,
        Comparison::Greater => 4,
        Comparison::Less => 5,
        Comparison::GreaterOrEqual => 6,
        Comparison::LessOrEqual => 7,
    }
}

fn data(rule: &Validation, links: &mut Links) -> Option<Vec<u8>> {
    let areas = clipped(&rule.ranges);
    if areas.is_empty() || areas.len() > ranges::MAX_AREAS {
        return None;
    }
    let base = ranges::corner(&rule.ranges);
    let mut formula = |text: &str, kind: Kind| ranges::formula(text, kind, base, links);
    let mut formulas = [Vec::new(), Vec::new()];
    let mut flags = 0;
    match &rule.criterion {
        Criterion::Any => {}
        Criterion::Limits {
            quantity,
            comparison,
            first,
            second,
        } => {
            flags |= match quantity {
                Quantity::Whole => 1,
                Quantity::Decimal => 2,
                Quantity::Date => 4,
                Quantity::Time => 5,
                Quantity::Length => 6,
            };
            flags |= sign(*comparison) << 20;
            formulas[0] = formula(first, Kind::Rule)?;
            if let Some(second) = second {
                formulas[1] = formula(second, Kind::Rule)?;
            }
        }
        Criterion::List { source, has_arrow } => {
            flags |= 3 | u32::from(!has_arrow) << 9;
            if source.starts_with('"') {
                // Пункты внутри строки разделяет нулевой знак.
                flags |= 1 << 7;
                formulas[0] = formula(&source.replace(',', "\0"), Kind::List)?;
            } else {
                formulas[0] = formula(source, Kind::List)?;
            }
        }
        Criterion::Formula(own) => {
            flags |= 7;
            formulas[0] = formula(own, Kind::Rule)?;
        }
        Criterion::Foreign(_) => return None,
    }
    flags |= match rule.severity {
        Severity::Stop => 0,
        Severity::Warning => 1 << 4,
        Severity::Information => 2 << 4,
    };
    flags |= u32::from(rule.skips_blank) << 8;
    flags |= u32::from(rule.shows_prompt) << 18 | u32::from(rule.shows_alert) << 19;
    let mut output = Vec::new();
    output.put_u32(flags);
    message(&rule.prompt.title, 32, &mut output);
    message(&rule.alert.title, 32, &mut output);
    message(&rule.prompt.text, 255, &mut output);
    message(&rule.alert.text, 255, &mut output);
    for tokens in &formulas {
        output.put_u16(tokens.len() as u16);
        output.put_u16(0);
        output.put(tokens);
    }
    ranges::put_all(&areas, &mut output);
    Some(output)
}
