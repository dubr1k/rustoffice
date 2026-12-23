//! Сверка записанного файла с тем, что в него записывали.

use ro_calc::{Range, Value};

use crate::{Entry, Ledger, Sheet};

impl Ledger {
    /// Одинаковы ли листы, значения, формулы и объединения. Оформление каждый
    /// формат приближает по-своему, его сверка не затрагивает.
    pub fn has_same_content(&self, other: &Self) -> bool {
        self.sheets.len() == other.sheets.len()
            && self
                .sheets
                .iter()
                .zip(&other.sheets)
                .all(|(own, other)| own.name == other.name && sheets(own, other))
    }
}

fn sheets(own: &Sheet, other: &Sheet) -> bool {
    let has_content = |entry: &&Entry| !entry.value.is_blank() || entry.formula.is_some();
    let cells = |sheet: &'_ Sheet| -> usize { sheet.cells.values().filter(has_content).count() };
    let sorted = |ranges: &[Range]| {
        let mut ranges = ranges.to_vec();
        ranges.sort_by_key(|range| (range.start, range.end));
        ranges
    };
    cells(own) == cells(other)
        && sorted(&own.merged) == sorted(&other.merged)
        && own
            .cells
            .iter()
            .filter(|(_, entry)| has_content(entry))
            .all(|(cell, entry)| {
                other.cells.get(cell).is_some_and(|other| {
                    let text = |entry: &Entry| {
                        let formula = entry.formula.as_ref();
                        formula.map(|formula| (formula.source.clone(), formula.kind))
                    };
                    same_value(&entry.value, &other.value) && text(entry) == text(other)
                })
            })
}

fn same_value(own: &Value, other: &Value) -> bool {
    match (own, other) {
        (Value::Number(own), Value::Number(other)) => {
            (own - other).abs() <= own.abs().max(other.abs()) * 1e-14
        }
        (own, other) => own == other,
    }
}
