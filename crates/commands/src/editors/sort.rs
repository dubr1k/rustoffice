//! Сортировка строк XLSX.

use ro_calc::{CellKey, parse_column};
use ro_i18n::{Language, Phrase, tr};
use ro_sheets::{EditError, Operation, SortArea, SortKey, Workbook};

use super::message;
use super::sheets::resolve;
use crate::scratch::Scratch;
use crate::{Change, CommandError, ErrorCode, SortBy};

/// Сколько номеров строк показывать в перечне изменений.
const MAX_SHOWN: usize = 50;

pub(super) fn sort(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    keys: &[SortBy],
    has_header: bool,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let book = scratch.model();
    let (sheet, range) = resolve(book, at)?;
    if range.is_single() {
        return Err(CommandError::invalid(&Phrase::new(
            "нужен диапазон строк, например «Итоги!A1:C10»",
            "a range of rows is needed, for example \"Totals!A1:C10\"",
        )));
    }
    if keys.is_empty() {
        return Err(CommandError::invalid(&Phrase::new(
            "в keys нужен хотя бы один столбец",
            "keys needs at least one column",
        )));
    }
    let known = keys.iter().map(|key| {
        let column = parse_column(&key.column).ok_or_else(|| {
            let column = &key.column;
            CommandError::with(ErrorCode::InvalidRequest, |language| {
                tr!(
                    language,
                    "column — буквы столбца, например «B», получено «{column}»",
                    "column is a column letter such as \"B\", got \"{column}\""
                )
            })
        })?;
        Ok(SortKey {
            column,
            descending: key.descending,
        })
    });
    let known = known.collect::<Result<Vec<SortKey>, CommandError>>()?;
    let area = SortArea { range, has_header };
    let edit = book
        .sort(sheet, area, &known)
        .map_err(|error| match error {
            EditError::Unsortable { .. } => CommandError::new(ErrorCode::Unsupported, &error),
            error => message(&error),
        })?;
    // Уже отсортированный диапазон не меняется.
    let Some(Operation::SortRows { range, order, .. }) = edit.operations.first() else {
        return Ok(Vec::new());
    };
    let start = book.address(CellKey::new(sheet, range.start));
    let moved = order.iter().enumerate();
    let moved = moved.filter(|(to, from)| *to != **from as usize).count();
    let list = |rows: &mut dyn Iterator<Item = u32>| {
        let rows = rows.take(MAX_SHOWN);
        let rows: Vec<String> = rows
            .map(|row| (range.start.row + row + 1).to_string())
            .collect();
        let tail = if order.len() > MAX_SHOWN { ", …" } else { "" };
        format!("{}{tail}", rows.join(", "))
    };
    let (old, new) = (
        list(&mut (0..range.rows())),
        list(&mut order.iter().copied()),
    );
    let change = Change {
        at: format!("{start}:{}", range.end),
        before: tr!(language, "строки {old}", "rows {old}"),
        after: tr!(
            language,
            "прежние строки по порядку: {new}. Перемещено: {moved}",
            "former rows in order: {new}. Moved: {moved}"
        ),
        ..Change::default()
    };
    scratch.commit(edit)?;
    Ok(vec![change])
}
