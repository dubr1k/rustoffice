//! Книга в том виде, в каком её сможет хранить OpenDocument.

use std::collections::HashMap;
use std::sync::Arc;

use ro_calc::{Cell, Formula, Value};
use ro_i18n::{Language, Phrase};
use ro_ledger::Ledger;
use ro_sheets::NumberFormat;

use crate::formula::{plain, write};

type Formulas = HashMap<(usize, Cell), String>;

/// Заменяет формулы без перевода их значениями и убирает знаки, которых не
/// бывает в XML.
pub(super) fn prepare(source: &Ledger) -> (Ledger, Formulas, Vec<Phrase>) {
    let mut ledger = source.clone();
    let mut formulas = HashMap::new();
    let mut notices = Vec::new();
    let mut is_whole = true;
    let mut translated: HashMap<String, Option<(Arc<Formula>, String)>> = HashMap::new();
    for (index, sheet) in ledger.sheets.iter_mut().enumerate() {
        // Такие пустые ячейки после записи неотличимы от остальных полей
        // строки. При сверке запретов их учитывает оформление строки.
        if sheet.extras.protection.is_some() {
            sheet.cells.retain(|cell, entry| {
                !entry.value.is_blank()
                    || entry.formula.is_some()
                    || sheet.rows.get(&cell.row).and_then(|row| row.look) != Some(entry.look)
            });
        }
        for (cell, entry) in &mut sheet.cells {
            if let Some(formula) = entry.formula.take() {
                let key = format!("{:?}{}", formula.kind, formula.source);
                let known = translated.entry(key).or_insert_with(|| {
                    let formula = Formula::from_expr(plain(&formula.expr), formula.kind);
                    let text = write(&formula)?;
                    Some((Arc::new(formula), text))
                });
                match known {
                    Some((formula, text)) => {
                        entry.formula = Some(Arc::clone(formula));
                        formulas.insert((index, *cell), text.clone());
                    }
                    None => is_whole = false,
                }
            }
            if let Value::Text(text) = &entry.value {
                let is_bad = |symbol: char| {
                    symbol.is_control() && !matches!(symbol, '\n' | '\t')
                        || matches!(symbol, '\u{FFFE}' | '\u{FFFF}')
                };
                if text.contains(is_bad) {
                    entry.value = Value::text(text.replace(is_bad, ""));
                    for run in &mut entry.runs {
                        run.text.retain(|symbol| !is_bad(symbol));
                    }
                }
                let is_empty = matches!(&entry.value, Value::Text(text) if text.is_empty());
                if is_empty && entry.formula.is_none() {
                    entry.value = Value::Blank;
                }
            }
        }
    }
    if !is_whole {
        notices.push(Phrase::new(
            "Часть формул записана значениями: в OpenDocument таких функций или ссылок нет",
            "Some formulas are written as values: OpenDocument has no such functions or references",
        ));
    }
    if source.has_tables {
        notices.push(Phrase::new(
            "Таблицы Excel стали обычными диапазонами",
            "Excel tables became plain ranges",
        ));
    }
    if source
        .sheets
        .iter()
        .any(|sheet| !sheet.extras.scenarios.is_empty())
    {
        notices.push(Phrase::new(
            "Сценарии Excel не перенесены в ODS, в ячейках остались текущие значения",
            "Excel scenarios were not exported to ODS, the cells retain their current values",
        ));
    }
    (ledger, formulas, notices)
}

/// Показывают ли прочитанные форматы то же самое. Записи одного формата могут
/// отличаться, поэтому сверяются образцы.
pub(super) fn has_same_formats(own: &Ledger, other: &Ledger) -> bool {
    let mut known: HashMap<(usize, usize), bool> = HashMap::new();
    let mut pairs = own
        .sheets
        .iter()
        .zip(&other.sheets)
        .flat_map(|(own, other)| {
            own.cells.iter().filter_map(|(cell, entry)| {
                let has_data = !entry.value.is_blank() || entry.formula.is_some();
                let again = other.cells.get(cell).filter(|_| has_data)?;
                Some((entry.look, again.look))
            })
        });
    pairs.all(|(first, second)| {
        *known.entry((first, second)).or_insert_with(|| {
            let looks = own.looks.get(first).zip(other.looks.get(second));
            looks.is_none_or(|(own, other)| same(&own.number, &other.number))
        })
    })
}

fn same(own: &str, other: &str) -> bool {
    if own == other {
        return true;
    }
    let samples = [0.0, 0.5, 12.0, 1234.567, -1234.567, 46_378.756, 1.5e7];
    let samples = samples.map(Value::Number);
    let samples = samples.iter().chain([&Value::Bool(true)]);
    let (own, other) = (NumberFormat::new(own), NumberFormat::new(other));
    let show = |format: &NumberFormat, value: &Value| {
        format
            .render(value, Language::English, false)
            .text
            .trim()
            .to_owned()
    };
    samples
        .into_iter()
        .all(|value| show(&own, value) == show(&other, value))
}
