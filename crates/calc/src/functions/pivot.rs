//! Итоги сводных таблиц: GETPIVOTDATA.

use super::Row;
use crate::address::{Cell, CellKey};
use crate::book::{PivotData, PivotPlaceKey};
use crate::coerce;
use crate::eval::Call;
use crate::value::{ErrorKind, Value};

pub(super) const TABLE: &[Row] = &[("GETPIVOTDATA", "sr(ss)*", get)];

fn get(c: &mut Call<'_, '_>) -> Result<Value, ErrorKind> {
    let name = c.text(0)?.trim().to_lowercase();
    let area = c.area(1)?;
    let mut wanted = Vec::new();
    for index in (2..c.len()).step_by(2) {
        if index + 1 >= c.len() {
            return Err(ErrorKind::Ref);
        }
        let field = c.text(index)?.trim().to_lowercase();
        let item = c.value(index + 1);
        if let Value::Error(kind) = item {
            return Err(kind);
        }
        wanted.push((field, item));
    }
    let book = c.evaluator.book;
    let pivot = book.pivots().iter().find(|pivot| {
        let is_here = |range: &crate::address::Range| range.contains(area.range.start);
        pivot.sheet == area.sheet && pivot.areas.iter().any(is_here)
    });
    let key = pivot.and_then(|pivot| find(pivot, &name, &wanted));
    match key {
        Some(key) => match c.evaluator.read(key) {
            Value::Error(kind) => Err(kind),
            value => Ok(value),
        },
        None => Err(ErrorKind::Ref),
    }
}

fn is_item(key: &PivotPlaceKey, (field, item): &(String, Value)) -> bool {
    if !key.names.contains(field) {
        return false;
    }
    let text = |value: &Value| match value {
        Value::Text(text) => Some(text.trim().to_lowercase()),
        Value::Number(number) => Some(crate::value::general_text(*number).to_lowercase()),
        _ => None,
    };
    let own = key.caption.as_ref().map(|caption| caption.to_lowercase());
    match (&key.value, item) {
        (Value::Blank, Value::Text(text)) if own.is_none() => {
            text.is_empty() || matches!(text.to_lowercase().as_str(), "(blank)" | "(пусто)")
        }
        (value, item) => {
            coerce::compare(value, item).is_eq()
                || text(item).is_some_and(|item| own.as_deref() == Some(&item))
                || text(item).is_some() && text(value) == text(item)
        }
    }
}

/// Ячейка, группы которой в точности совпадают с запрошенными.
fn find(pivot: &PivotData, name: &str, wanted: &[(String, Value)]) -> Option<CellKey> {
    let by_name = |place: usize| {
        let names = |names: &Vec<String>| names.get(place).is_some_and(|own| own == name);
        pivot.values.iter().position(names)
    };
    let value = by_name(0).or_else(|| by_name(1))?;
    // Поле фильтра с тем же значением ничего не меняет.
    let rest: Vec<_> = wanted
        .iter()
        .filter(|pair| !pivot.pages.iter().any(|key| is_item(key, pair)))
        .collect();
    let covers = |keys: &[PivotPlaceKey]| {
        keys.iter()
            .all(|key| rest.iter().any(|pair| is_item(key, pair)))
    };
    let columns: Vec<_> = pivot
        .columns
        .iter()
        .filter(|(_, own, keys)| own.is_none_or(|own| own == value) && covers(keys))
        .collect();
    let rows = pivot.rows.iter();
    let rows = rows.filter(|(_, own, keys)| own.is_none_or(|own| own == value) && covers(keys));
    for (row, _, keys) in rows {
        let found = columns
            .iter()
            .find(|(_, _, own)| own.len() + keys.len() == rest.len());
        if let Some((column, ..)) = found {
            return Some(CellKey::new(pivot.sheet, Cell::new(*row, *column)));
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::address::{Range, SheetId};

    #[test]
    fn total_is_found_by_the_exact_groups() {
        let key = |field: &str, value: Value| PivotPlaceKey {
            names: vec![field.into()],
            value,
            caption: None,
        };
        let north = || key("город", Value::text("Север"));
        let pivot = PivotData {
            sheet: SheetId(0),
            areas: vec![Range::new(Cell::new(2, 0), Cell::new(5, 2))],
            values: vec![vec!["сумма по полю итог".into(), "итог".into()]],
            rows: vec![(4, None, vec![north()]), (5, None, Vec::new())],
            columns: vec![
                (1, Some(0), vec![key("год", Value::Number(2026.0))]),
                (2, Some(0), Vec::new()),
            ],
            pages: Vec::new(),
        };
        let at = |pairs: &[(&str, Value)]| {
            let pairs = pairs
                .iter()
                .map(|(name, value)| (name.to_string(), value.clone()));
            find(&pivot, "итог", &pairs.collect::<Vec<_>>()).map(|key| key.cell)
        };
        let year = ("год", Value::text("2026"));
        let city = ("город", Value::text("север"));
        assert_eq!(at(&[]), Some(Cell::new(5, 2)));
        assert_eq!(at(std::slice::from_ref(&city)), Some(Cell::new(4, 2)));
        assert_eq!(at(&[year, city]), Some(Cell::new(4, 1)));
        assert_eq!(at(&[("город", Value::text("Юг"))]), None);
    }
}
