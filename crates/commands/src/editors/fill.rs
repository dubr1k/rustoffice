//! Продолжение ряда в ячейках XLSX.

use ro_calc::{Cell, Range};
use ro_i18n::{Language, Phrase};
use ro_sheets::{DateUnit, SeriesKind, Workbook};

use super::message;
use super::sheets::{resolve, tracked};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Series};

/// `to` может включать образец или начинаться сразу после него.
pub(super) fn extend(
    scratch: &mut Scratch<Workbook>,
    (from, to): (&str, &str),
    series: Series,
    step: Option<f64>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let kind = kind(series, step)?;
    let (sheet, source) = resolve(scratch.model(), from)?;
    let (target_sheet, target) = resolve(scratch.model(), to)?;
    let whole = Range::new(
        Cell::new(
            source.start.row.min(target.start.row),
            source.start.column.min(target.start.column),
        ),
        Cell::new(
            source.end.row.max(target.end.row),
            source.end.column.max(target.end.column),
        ),
    );
    // Между образцом и диапазоном не должно остаться ячеек, которых в запросе
    // нет: иначе правка вышла бы за названное место.
    let size = |range: Range| u64::from(range.rows()) * u64::from(range.columns());
    let shared = source.intersection(&target).map_or(0, size);
    if sheet != target_sheet || size(whole) != size(source) + size(target) - shared {
        return Err(CommandError::invalid(&Phrase::new(
            "to должен продолжать from на том же листе без пропусков",
            "to must continue from on the same sheet without gaps",
        )));
    }
    tracked(scratch, sheet, whole, language, |book| {
        let edit = book.extend(sheet, source, whole, kind);
        edit.map_err(|error| message(&error))
    })
}

fn kind(series: Series, step: Option<f64>) -> Result<SeriesKind, CommandError> {
    let wrong = || {
        CommandError::invalid(&Phrase::new(
            "проверьте step: для дат нужно целое число, для auto и copy шаг не задают",
            "check step: dates need a whole number, auto and copy take no step",
        ))
    };
    let dates = |unit| {
        let step = step.unwrap_or(1.0);
        let is_whole = step.fract() == 0.0 && step.abs() <= 100_000.0;
        match is_whole {
            true => Ok(SeriesKind::Dates(unit, step as i32)),
            false => Err(wrong()),
        }
    };
    match series {
        _ if step.is_some_and(|step| !step.is_finite()) => Err(wrong()),
        Series::Auto | Series::Copy if step.is_some() => Err(wrong()),
        Series::Auto => Ok(SeriesKind::Auto),
        Series::Copy => Ok(SeriesKind::Copy),
        Series::Linear => Ok(SeriesKind::Linear(step)),
        Series::Growth => Ok(SeriesKind::Growth(step)),
        Series::Days => dates(DateUnit::Day),
        Series::Weekdays => dates(DateUnit::Weekday),
        Series::Months => dates(DateUnit::Month),
        Series::Years => dates(DateUnit::Year),
    }
}
