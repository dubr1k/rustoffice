//! Записи источника: столбцы с именами из первой строки.

use std::collections::{HashMap, HashSet};

use ro_calc::numeric::round15;
use ro_calc::order::Rank;
use ro_calc::{Cell, CellKey, ErrorKind, Value};
use ro_i18n::Phrase;

use super::{PivotField, PivotItem, PivotOrder, PivotSource};
use crate::{EditError, Workbook};

/// Больше ячеек источника за одно обновление не читаем.
const MAX_SOURCE: u64 = 20_000_000;
/// Больше разных значений одного поля Excel не показывает.
const MAX_ITEMS: usize = 1_048_576;

const NO_SOURCE: Phrase = Phrase::new(
    "источник сводной таблицы удалён или лежит вне книги",
    "the source of the pivot table was removed or lies outside the workbook",
);
const NO_RECORDS: Phrase = Phrase::new(
    "источнику сводной таблицы нужны строка заголовков и хотя бы одна строка данных",
    "a pivot table source needs a header row and at least one row of data",
);
const NO_NAME: Phrase = Phrase::new(
    "у столбца источника пустой заголовок, впишите его",
    "a source column has an empty header, fill it in",
);
const TOO_LARGE: Phrase = Phrase::new(
    "источник слишком велик для сводной таблицы",
    "the source is too large for a pivot table",
);

/// Копия данных, по которой построена сводная.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct PivotRecords {
    pub names: Vec<String>,
    /// Значения по столбцам.
    pub columns: Vec<Vec<Value>>,
    /// Столбцы, где все числа — даты.
    pub dates: Vec<bool>,
}

impl PivotRecords {
    pub fn len(&self) -> usize {
        self.columns.first().map_or(0, Vec::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

/// Значение для сравнения: регистр букв Excel не различает.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(super) enum Key {
    Blank,
    Number(u64),
    Text(String),
    Bool(bool),
    Error(ErrorKind),
}

impl Key {
    pub fn new(value: &Value) -> Self {
        match value {
            Value::Number(number) => Self::Number((round15(*number) + 0.0).to_bits()),
            Value::Text(text) if text.is_empty() => Self::Blank,
            Value::Text(text) => Self::Text(text.to_lowercase()),
            Value::Bool(flag) => Self::Bool(*flag),
            Value::Error(kind) => Self::Error(*kind),
            _ => Self::Blank,
        }
    }
}

/// Разные значения столбца в порядке появления. На их номера ссылаются все
/// сводные, у которых эти данные общие.
#[derive(Debug, Clone, Default)]
pub struct SharedItems {
    pub values: Vec<Value>,
    places: HashMap<Key, usize>,
}

impl SharedItems {
    pub fn new(column: &[Value]) -> Self {
        let mut output = Self::default();
        for value in column {
            let key = Key::new(value);
            if let std::collections::hash_map::Entry::Vacant(place) = output.places.entry(key) {
                let is_blank = matches!(place.key(), Key::Blank);
                place.insert(output.values.len());
                output.values.push(match is_blank {
                    true => Value::Blank,
                    false => value.clone(),
                });
            }
        }
        output
    }

    pub fn place(&self, value: &Value) -> Option<usize> {
        self.places.get(&Key::new(value)).copied()
    }
}

/// Дни, которые Excel умеет показать.
const DATES: std::ops::Range<f64> = 1.0..ro_calc::datetime::MAX_SERIAL;

impl Workbook {
    pub(super) fn records(&self, source: &PivotSource) -> Result<PivotRecords, EditError> {
        let place = self.pivot_source(source);
        let (sheet, mut range) = place.ok_or(EditError::Rule(NO_SOURCE))?;
        let extent = self.book.sheet(sheet).map(|data| data.extent());
        let extent = extent.ok_or(EditError::Rule(NO_SOURCE))?;
        range.end.row = range.end.row.min(extent.row);
        if range.end.row <= range.start.row {
            return Err(EditError::Rule(NO_RECORDS));
        }
        if u64::from(range.rows()) * u64::from(range.columns()) > MAX_SOURCE {
            return Err(EditError::Rule(TOO_LARGE));
        }
        let mut output = PivotRecords {
            names: Vec::new(),
            columns: Vec::new(),
            dates: Vec::new(),
        };
        let mut used = HashSet::new();
        for column in range.start.column..=range.end.column {
            let at = |row| CellKey::new(sheet, Cell::new(row, column));
            // Пробелы по краям заголовка Excel сохраняет, по ним узнаётся поле.
            // Денежный формат дописывает к показанному тексту свои.
            let title = match self.book.value(at(range.start.row)) {
                Value::Text(text) => text.to_string(),
                _ => self.source_label(at(range.start.row)).trim().to_owned(),
            };
            if title.trim().is_empty() {
                return Err(EditError::Rule(NO_NAME));
            }
            // Повторный заголовок получает номер, как в Excel.
            let mut names = std::iter::once(title.to_owned())
                .chain((2..).map(|number: u32| format!("{title}{number}")));
            let name = names.find(|name| used.insert(name.to_lowercase()));
            output.names.push(name.unwrap_or_default());
            let rows = range.start.row + 1..=range.end.row;
            let values: Vec<Value> = rows.clone().map(|row| self.book.value(at(row))).collect();
            let mut numbers = rows
                .zip(&values)
                .filter_map(|(row, value)| match value {
                    Value::Number(number) => Some((row, *number)),
                    _ => None,
                })
                .peekable();
            let is_date = numbers.peek().is_some()
                && numbers.all(|(row, number)| {
                    DATES.contains(&number) && self.format(at(row)).number.is_date()
                });
            output.dates.push(is_date);
            output.columns.push(values);
        }
        Ok(output)
    }
}

/// Значения поля после обновления: прежние остаются на местах вместе с
/// отбором, исчезнувшие уходят, новые добавляются.
pub(super) fn update_items(
    field: &mut PivotField,
    values: &[Value],
    by_lists: bool,
) -> Result<(), EditError> {
    let mut wanted = HashMap::new();
    let mut fresh = Vec::new();
    for value in values {
        let key = Key::new(value);
        if !wanted.contains_key(&key) {
            wanted.insert(key.clone(), fresh.len());
            fresh.push((key, value));
        }
    }
    if fresh.len() > MAX_ITEMS {
        return Err(EditError::Rule(TOO_LARGE));
    }
    // Отбор одного значения не должен показать новые.
    let shown = field.items.iter().filter(|item| !item.is_hidden).count();
    let hides_new = shown == 1 && field.items.len() > 1;
    let mut known = HashSet::new();
    let mut items = std::mem::take(&mut field.items);
    items.retain(|item| {
        let key = Key::new(&item.value);
        wanted.contains_key(&key) && known.insert(key)
    });
    let added = fresh.into_iter().filter(|(key, _)| !known.contains(key));
    items.extend(added.map(|(key, value)| PivotItem {
        value: match key {
            Key::Blank => Value::Blank,
            _ => value.clone(),
        },
        caption: None,
        is_hidden: hides_new,
        is_collapsed: false,
        is_empty: false,
    }));
    if items.iter().all(|item| item.is_hidden) {
        for item in &mut items {
            item.is_hidden = false;
        }
    }
    let descending = match field.order {
        PivotOrder::Manual => None,
        PivotOrder::Descending => Some(true),
        PivotOrder::Ascending | PivotOrder::ByValue { .. } => Some(false),
    };
    if let Some(descending) = descending {
        let is_ranged = |own: &super::PivotGroup| !matches!(own.by, super::GroupBy::Items { .. });
        if field.group.as_ref().is_some_and(is_ranged) {
            // Порядок групп задаёт календарь: пустые даты идут перед первой.
            let place = |item: &PivotItem| match &item.value {
                Value::Blank => f64::NEG_INFINITY,
                Value::Number(number) => *number,
                _ => f64::INFINITY,
            };
            items.sort_by(|a, b| place(a).total_cmp(&place(b)));
            if descending {
                items.reverse();
            }
        } else {
            items.sort_by_cached_key(|item| Ordered(Rank::new(&item.value), descending));
            if by_lists {
                sort_by_list(&mut items, descending);
            }
        }
    }
    field.items = items;
    Ok(())
}

/// Ставит месяцы и дни недели по календарю, как Excel. Если среди подписей
/// есть посторонняя, остаётся алфавит.
pub(super) fn sort_by_list(items: &mut [PivotItem], descending: bool) {
    let texts: Option<Vec<&str>> = items
        .iter()
        .filter(|item| !item.value.is_blank())
        .map(|item| match &item.value {
            Value::Text(text) => Some(&**text),
            _ => None,
        })
        .collect();
    let Some(places) = texts.and_then(|texts| crate::series::labels::places(&texts)) else {
        return;
    };
    // Пустые подписи уже последние, поэтому места идут подряд с начала.
    let count = places.len();
    let mut order: Vec<usize> = (0..count).collect();
    order.sort_by_key(|at| match descending {
        true => -places[*at],
        false => places[*at],
    });
    let sorted: Vec<PivotItem> = order.iter().map(|at| items[*at].clone()).collect();
    items[..count].clone_from_slice(&sorted);
}

struct Ordered(Rank, bool);

impl PartialEq for Ordered {
    fn eq(&self, other: &Self) -> bool {
        self.cmp(other).is_eq()
    }
}

impl Eq for Ordered {}

impl PartialOrd for Ordered {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Ord for Ordered {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.0.compare(&other.0, self.1)
    }
}
