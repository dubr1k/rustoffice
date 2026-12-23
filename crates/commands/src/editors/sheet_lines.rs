//! Закрепление областей, скрытие и показ строк и столбцов XLSX.

use std::collections::BTreeSet;

use ro_calc::syntax::quote_sheet;
use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range, SheetId, column_name};
use ro_i18n::{Language, tr};
use ro_sheets::{SheetLine, Workbook};
use serde_json::{Value, json};

use super::message;
use crate::scratch::Scratch;
use crate::{Change, CommandError};

/// Больше участков в кратком обзоре листа не перечисляется.
const MAX_RUNS: usize = 50;

pub(super) fn freeze(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    rows: u32,
    columns: u32,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let sheet = super::sheet_list::named(scratch.model(), at)?;
    let state = |book: &Workbook| {
        let frozen = book.layout(sheet).map(|layout| layout.frozen);
        let Cell { row, column } = frozen.unwrap_or_default();
        match (row, column) {
            (0, 0) => language
                .pick("нет закрепления", "nothing frozen")
                .to_owned(),
            _ => tr!(
                language,
                "закреплено строк: {row}, столбцов: {column}",
                "frozen rows: {row}, columns: {column}"
            ),
        }
    };
    let before = state(scratch.model());
    let edit = scratch.model().freeze(sheet, Cell::new(rows, columns));
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    let book = scratch.model();
    let name = book.book.sheet(sheet).map(|sheet| quote_sheet(&sheet.name));
    Ok(vec![Change {
        at: name.unwrap_or_default().to_string(),
        before,
        after: state(book),
        ..Change::default()
    }])
}

/// Строки или столбцы целиком: `Итоги!B:C`, `Итоги!3:5`. Адрес ячеек сюда не
/// подходит, имя листа тоже.
pub(super) fn whole_lines(book: &Workbook, at: &str) -> Option<(SheetId, SheetLine, u32, u32)> {
    if !at.rsplit('!').next()?.contains(':') {
        return None;
    }
    let (sheet, range) = super::sheets::resolve(book, at).ok()?;
    let Range { start, end } = range;
    match (range.rows() == MAX_ROWS, range.columns() == MAX_COLUMNS) {
        (true, false) => Some((sheet, SheetLine::Columns, start.column, end.column)),
        (false, true) => Some((sheet, SheetLine::Rows, start.row, end.row)),
        _ => None,
    }
}

pub(super) fn hide(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    (sheet, line, first, last): (SheetId, SheetLine, u32, u32),
    hidden: bool,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let state = |book: &Workbook| {
        let known = book.hidden_lines(sheet, line).range(first..=last).copied();
        match names(known.collect::<BTreeSet<u32>>().iter(), line).join(", ") {
            none if none.is_empty() => language.pick("видны", "visible").to_owned(),
            names => tr!(language, "скрыты {names}", "hidden {names}"),
        }
    };
    let book = scratch.model();
    let before = state(book);
    let edit = match hidden {
        true => book.hide_lines(sheet, line, first, last),
        false => book.show_lines(sheet, line, first, last),
    };
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before,
        after: state(scratch.model()),
        ..Change::default()
    }])
}

/// Сплошные участки номеров как адреса: `B:C`, `3:5`.
fn names<'a>(lines: impl Iterator<Item = &'a u32>, line: SheetLine) -> Vec<String> {
    let mut runs: Vec<(u32, u32)> = Vec::new();
    for index in lines.copied() {
        match runs.last_mut() {
            Some((_, last)) if *last + 1 == index => *last = index,
            _ => runs.push((index, index)),
        }
    }
    let name = |index: u32| match line {
        SheetLine::Rows => (index + 1).to_string(),
        SheetLine::Columns => column_name(index),
    };
    let shown = runs.iter().take(MAX_RUNS);
    let mut names: Vec<String> = shown
        .map(|(first, last)| format!("{}:{}", name(*first), name(*last)))
        .collect();
    if runs.len() > MAX_RUNS {
        names.push("…".to_owned());
    }
    names
}

/// Закрепление листа для обзора книги.
pub(super) fn frozen(book: &Workbook, sheet: SheetId) -> Option<Value> {
    let Cell { row, column } = book.layout(sheet)?.frozen;
    ((row, column) != (0, 0)).then(|| json!({"rows": row, "columns": column}))
}

/// Скрытые вручную строки или столбцы листа для обзора книги.
pub(super) fn hidden(book: &Workbook, sheet: SheetId, line: SheetLine) -> Option<Vec<String>> {
    let lines = book.hidden_lines(sheet, line);
    (!lines.is_empty()).then(|| names(lines.iter(), line))
}
