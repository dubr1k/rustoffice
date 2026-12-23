//! Какие строки проходят условие столбца.

use std::collections::BTreeSet;

use ro_calc::{Cell, CellKey, Criterion, Range, SheetId, Value};
use ro_i18n::Language;

use super::criterion::{ColumnFilter, Join, Test, Top};
use super::{COLUMN, DateGroup, calendar};
use crate::{EditError, Workbook};

/// Условие, подготовленное к проверке строк.
pub(super) enum Matcher {
    Values(BTreeSet<String>, Option<DateGroup>),
    Tests(Criterion, Option<(Join, Criterion)>),
    AtLeast(f64),
    AtMost(f64),
    Above(f64),
    Below(f64),
    Quarter(u32),
    Blank,
    /// В столбце нет чисел, сравнивать не с чем.
    Nothing,
}

fn criterion(test: &Test) -> Criterion {
    let operand = match test.operand.trim().is_empty() {
        true => "",
        false => &test.operand,
    };
    Criterion::new(test.relation, operand, Language::English)
}

impl Matcher {
    pub fn new(filter: &ColumnFilter, numbers: impl FnOnce() -> Vec<f64>) -> Self {
        let level =
            |level: Option<f64>, matcher: fn(f64) -> Self| level.map_or(Self::Nothing, matcher);
        match filter {
            ColumnFilter::Values { list, group } => {
                let folded = list.iter().map(|value| value.to_lowercase());
                Self::Values(folded.collect(), *group)
            }
            ColumnFilter::Tests { first, second } => {
                let second = second.as_ref();
                let second = second.map(|(join, test)| (*join, criterion(test)));
                Self::Tests(criterion(first), second)
            }
            ColumnFilter::Top(top) => level(
                last(*top, numbers()),
                if top.is_bottom {
                    Self::AtMost
                } else {
                    Self::AtLeast
                },
            ),
            ColumnFilter::Average { is_above } => level(
                average(&numbers()),
                if *is_above { Self::Above } else { Self::Below },
            ),
            ColumnFilter::Quarter(quarter) => Self::Quarter(*quarter),
            ColumnFilter::Blank => Self::Blank,
        }
    }

    pub fn accepts(&self, book: &Workbook, key: CellKey) -> Result<bool, EditError> {
        let compare = |check: &dyn Fn(f64) -> bool| {
            let value = book.filtered_value(key)?;
            Ok(matches!(value, Value::Number(number) if check(number)))
        };
        match self {
            Self::Values(values, group) => {
                let value = book.grouped_value(key, *group)?.to_lowercase();
                let is_wider = |length| {
                    let period = value.get(..length);
                    period.is_some_and(|period| values.contains(period))
                };
                let has_wider =
                    *group == Some(DateGroup::Mixed) && [4, 7].into_iter().any(is_wider);
                Ok(values.contains(&value) || has_wider)
            }
            Self::Tests(first, second) => {
                let value = book.filtered_value(key)?;
                let is_first = first.matches(&value);
                Ok(match second {
                    None => is_first,
                    Some((Join::And, second)) => is_first && second.matches(&value),
                    Some((Join::Or, second)) => is_first || second.matches(&value),
                })
            }
            Self::AtLeast(level) => compare(&|number| number >= *level),
            Self::AtMost(level) => compare(&|number| number <= *level),
            Self::Above(level) => compare(&|number| number > *level),
            Self::Below(level) => compare(&|number| number < *level),
            Self::Quarter(quarter) => {
                if book.filtered_value(key)?.is_blank() {
                    return Ok(false);
                }
                let date = book.calendar_day(key, true);
                let date = date.ok_or(EditError::Locked(calendar::CALENDAR))?;
                Ok((date.month - 1) / 3 + 1 == *quarter)
            }
            Self::Blank => Ok(book.filtered_value(key)?.is_blank()),
            Self::Nothing => {
                book.filtered_value(key)?;
                Ok(false)
            }
        }
    }
}

/// Последнее из первых чисел. Процент округляется вниз, но не до нуля.
fn last(top: Top, mut numbers: Vec<f64>) -> Option<f64> {
    numbers.sort_by(f64::total_cmp);
    if !top.is_bottom {
        numbers.reverse();
    }
    let count = match top.is_percent {
        true => numbers.len() * top.count as usize / 100,
        false => top.count as usize,
    };
    let count = count.clamp(1, numbers.len().max(1));
    numbers.get(count - 1).copied()
}

fn average(numbers: &[f64]) -> Option<f64> {
    let count = numbers.len() as f64;
    (count > 0.0).then(|| numbers.iter().sum::<f64>() / count)
}

impl Workbook {
    /// Граница первых строк или среднее столбца. Excel хранит их рядом с
    /// условием.
    pub fn filter_level(
        &self,
        sheet: SheetId,
        range: Range,
        column: u32,
        filter: &ColumnFilter,
    ) -> Option<f64> {
        let numbers = || self.filter_numbers(sheet, range, column);
        match filter {
            ColumnFilter::Top(top) => last(*top, numbers()),
            ColumnFilter::Average { .. } => average(&numbers()),
            _ => None,
        }
    }

    pub(super) fn filter_numbers(&self, sheet: SheetId, range: Range, column: u32) -> Vec<f64> {
        let rows = range.start.row + 1..=range.end.row;
        rows.filter_map(
            |row| match self.book.value(CellKey::new(sheet, Cell::new(row, column))) {
                Value::Number(number) => Some(number),
                _ => None,
            },
        )
        .collect()
    }

    /// Значение ключевой ячейки, если по нему можно отбирать.
    fn filtered_value(&self, key: CellKey) -> Result<Value, EditError> {
        let view = self.book.view(key);
        let is_ready =
            view.state == ro_calc::CalculationState::Current && view.spilled_from.is_none();
        match view.value {
            value @ (Value::Blank | Value::Text(_) | Value::Number(_)) if is_ready => Ok(value),
            _ => Err(EditError::Locked(COLUMN)),
        }
    }
}
