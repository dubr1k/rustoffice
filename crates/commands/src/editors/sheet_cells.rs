//! Границы и объединение ячеек XLSX.

use ro_calc::{Range, SheetId};
use ro_i18n::{Language, Phrase};
use ro_sheets::{BorderLine, BorderSides, CellBorder, Workbook};

use super::message;
use super::sheets::{resolve, tracked, whole};
use crate::edit::{CellLine, CellSides};
use crate::formatting::parse_color;
use crate::scratch::Scratch;
use crate::{Change, CommandError};

/// Прямоугольник от одной ячейки до другой. Второй адрес без имени листа
/// относится к листу первого.
fn area(book: &Workbook, at: &str, to: &str) -> Result<(SheetId, Range), CommandError> {
    let (sheet, first) = resolve(book, at)?;
    let last = book.parse_range(to, sheet);
    let (other, last) = last.ok_or_else(|| CommandError::unknown_address(to))?;
    if other != sheet {
        return Err(CommandError::invalid(&Phrase::new(
            "at и to должны быть на одном листе",
            "at and to must be on the same sheet",
        )));
    }
    let start = ro_calc::Cell::new(
        first.start.row.min(last.start.row),
        first.start.column.min(last.start.column),
    );
    let end = ro_calc::Cell::new(
        first.end.row.max(last.end.row),
        first.end.column.max(last.end.column),
    );
    Ok((sheet, Range::new(start, end)))
}

pub(super) fn covers(book: &Workbook, scope: &str, at: &str, to: &str) -> bool {
    let (Ok((home, scope)), Ok((sheet, range))) = (resolve(book, scope), area(book, at, to)) else {
        return false;
    };
    home == sheet
        && scope.contains(range.start)
        && scope.contains(range.end)
        && book.range_is_visible(sheet, range)
}

pub(super) fn set_borders(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    sides: CellSides,
    line: CellLine,
    color: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let color = color.map(parse_color).transpose()?;
    let kind = match line {
        CellLine::None => None,
        CellLine::Thin => Some(BorderLine::Thin),
        CellLine::Medium => Some(BorderLine::Medium),
        CellLine::Thick => Some(BorderLine::Thick),
        CellLine::Dashed => Some(BorderLine::Dashed),
        CellLine::Dotted => Some(BorderLine::Dotted),
        CellLine::Hair => Some(BorderLine::Hair),
        CellLine::Double => Some(BorderLine::Double),
    };
    if kind.is_none() && color.is_some() {
        return Err(CommandError::invalid(&Phrase::new(
            "цвет не сочетается с line, равным none",
            "color cannot be used when line is none",
        )));
    }
    let wanted = match sides {
        CellSides::All => BorderSides::All,
        CellSides::Outline => BorderSides::Outline,
        CellSides::Inside => BorderSides::Inside,
        CellSides::Left => BorderSides::Left,
        CellSides::Right => BorderSides::Right,
        CellSides::Top => BorderSides::Top,
        CellSides::Bottom => BorderSides::Bottom,
    };
    let (sheet, range) = resolve(scratch.model(), at)?;
    let border = kind.map(|line| CellBorder { line, color });
    let edit = scratch
        .model()
        .set_borders(&whole(sheet, range), wanted, border);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    let name = |value: serde_json::Result<serde_json::Value>| {
        let value = value.unwrap_or_default();
        value.as_str().unwrap_or_default().to_owned()
    };
    let (sides, line) = (
        name(serde_json::to_value(sides)),
        name(serde_json::to_value(line)),
    );
    Ok(vec![Change {
        at: at.to_owned(),
        after: format!("{sides}: {line}"),
        ..Change::default()
    }])
}

pub(super) fn merge(
    scratch: &mut Scratch<Workbook>,
    at: &str,
    to: &str,
    discard: bool,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let (sheet, range) = area(scratch.model(), at, to)?;
    let mut changes = vec![Change {
        at: at.to_owned(),
        after: range.to_string(),
        ..Change::default()
    }];
    // Следом перечислены ячейки, данные которых удалены.
    changes.extend(tracked(scratch, sheet, range, language, |book| {
        let edit = book.merge(&whole(sheet, range), discard);
        edit.map_err(|error| message(&error))
    })?);
    Ok(changes)
}

pub(super) fn split(
    scratch: &mut Scratch<Workbook>,
    at: &str,
) -> Result<Vec<Change>, CommandError> {
    let (sheet, range) = resolve(scratch.model(), at)?;
    let layout = scratch.model().layout(sheet).into_iter();
    let before: Vec<String> = layout
        .flat_map(|layout| &layout.merged)
        .filter(|known| known.intersection(&range).is_some())
        .map(Range::to_string)
        .collect();
    let edit = scratch.model().unmerge(&whole(sheet, range));
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(vec![Change {
        at: at.to_owned(),
        before: before.join(", "),
        ..Change::default()
    }])
}
