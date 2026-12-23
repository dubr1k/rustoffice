//! Сверка записанной книги с исходной.
//!
//! Файл XLSB читается заново и сравнивается по листам: объединения, значения
//! и смысл формул. Запись формулы может отличаться пробелами и скобками,
//! поэтому сравниваются разобранные выражения.

use ro_calc::{Cell, Environment, ErrorKind, Range, Value};
use ro_codecs::Limits;
use ro_ledger::{Entry, Ledger, Sheet};

use crate::XlsbError;
use crate::lost::Lost;

pub fn is_same(
    source: &[u8],
    copy: Vec<u8>,
    lost: &Lost,
    limits: &Limits,
    environment: &Environment,
) -> Result<bool, XlsbError> {
    let read = |bytes: Vec<u8>| ro_ledger::read(bytes, limits, environment.clone());
    let (own, other): (Ledger, Ledger) = (read(source.to_vec())?, read(copy)?);
    let sheets = own.sheets.iter().zip(&other.sheets);
    Ok(own.sheets.len() == other.sheets.len()
        && sheets.enumerate().all(|(index, (own, other))| {
            own.name == other.name
                && sorted(&own.merged) == sorted(&other.merged)
                && cells(index, own, other, lost)
        }))
}

fn sorted(ranges: &[Range]) -> Vec<Range> {
    let mut ranges = ranges.to_vec();
    ranges.sort_by_key(|range| (range.start, range.end));
    ranges
}

fn cells(index: usize, own: &Sheet, other: &Sheet, lost: &Lost) -> bool {
    let blank = Entry::default();
    let is_same = |cell: &Cell, own: &Entry, other: &Entry| {
        let is_known = lost.cells.contains(&(index, *cell));
        // Без сохранённого результата Excel вычислит формулу при открытии.
        let is_empty = own.formula.is_some() && own.value.is_blank();
        (is_empty || same_value(&own.value, &other.value)) && (is_known || same_formula(own, other))
    };
    let mut kept = own.cells.iter();
    let mut found = other.cells.iter();
    kept.all(|(cell, entry)| is_same(cell, entry, other.cells.get(cell).unwrap_or(&blank)))
        && found.all(|(cell, entry)| {
            own.cells.contains_key(cell) || entry.value.is_blank() && entry.formula.is_none()
        })
}

fn same_formula(own: &Entry, other: &Entry) -> bool {
    match (&own.formula, &other.formula) {
        (Some(own), Some(other)) => own.kind == other.kind && own.expr == other.expr,
        (None, None) => true,
        _ => false,
    }
}

fn same_value(own: &Value, other: &Value) -> bool {
    match (own, other) {
        (Value::Number(own), Value::Number(other)) => {
            (own - other).abs() <= own.abs().max(other.abs()) * 1e-14
        }
        // Ошибок новых версий в двоичной записи нет, их заменяет #ЗНАЧ!.
        (Value::Error(own), Value::Error(other)) => own == other || *other == ErrorKind::Value,
        (own, other) => own == other,
    }
}
