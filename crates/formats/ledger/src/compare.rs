//! Сверка записанного файла с тем, что в него записывали.

use ro_calc::{Range, Value};

use crate::{Entry, Ledger, Sheet};

impl Ledger {
    /// После экспорта защищённого бланка проверяем также пустые поля ввода
    /// и скрытие формул. Номера оформлений при этом могут измениться.
    pub fn has_same_protection(&self, other: &Self) -> bool {
        self.protection == other.protection
            && self.sheets.len() == other.sheets.len()
            && self.sheets.iter().zip(&other.sheets).all(|(a, b)| {
                a.visibility == b.visibility
                    && a.extras.protection == b.extras.protection
                    && (a.extras.protection.is_none()
                        || (self.flags(0) == other.flags(0)
                            && self.column_flags(a) == other.column_flags(b)
                            && self.row_flags(a).eq(other.row_flags(b))
                            && self.cell_flags(a).eq(other.cell_flags(b))))
            })
    }

    fn flags(&self, index: usize) -> (bool, bool) {
        self.looks
            .get(index)
            .map_or((true, false), |look| (look.is_locked, look.hides_formula))
    }

    fn cell_flags<'a>(
        &'a self,
        sheet: &'a Sheet,
    ) -> impl Iterator<Item = (ro_calc::Cell, (bool, bool))> + 'a {
        sheet
            .cells
            .iter()
            .map(|(cell, entry)| (*cell, self.flags(entry.look)))
    }

    fn row_flags<'a>(&'a self, sheet: &'a Sheet) -> impl Iterator<Item = (u32, (bool, bool))> + 'a {
        sheet
            .rows
            .iter()
            .filter_map(|(row, own)| Some((*row, self.flags(own.look?))))
    }

    fn column_flags(&self, sheet: &Sheet) -> Vec<(u32, u32, (bool, bool))> {
        let mut spans: Vec<(u32, u32, (bool, bool))> = Vec::new();
        for column in &sheet.columns {
            let flags = self.flags(column.look);
            if flags == self.flags(0) {
                continue;
            }
            if let Some((_, last, known)) = spans.last_mut()
                && *known == flags
                && last.checked_add(1) == Some(column.first)
            {
                *last = column.last;
            } else {
                spans.push((column.first, column.last, flags));
            }
        }
        spans
    }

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
