//! Закрепление областей, скрытие и показ строк и столбцов листа.

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS};
use ro_sheets::{EditError, SheetLine, SheetsSession, SheetsTransaction};

use super::Line;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LineAction {
    /// Закрепляет строки выше выделенной ячейки и столбцы левее неё.
    Freeze,
    /// Закрепляет первую строку или первый столбец.
    FreezeFirst(Line),
    Unfreeze,
    Hide(Line),
    /// Показывает скрытое внутри выделения или рядом с ним.
    Show(Line),
}

impl From<LineAction> for super::Action {
    fn from(action: LineAction) -> Self {
        Self::Lines(action)
    }
}

impl From<Line> for SheetLine {
    fn from(line: Line) -> Self {
        match line {
            Line::Rows => Self::Rows,
            Line::Columns => Self::Columns,
        }
    }
}

/// Первая и последняя выделенные строки или столбцы.
fn chosen(session: &SheetsSession, line: Line) -> (u32, u32) {
    let range = session.selection().range();
    match line {
        Line::Rows => (range.start.row, range.end.row),
        Line::Columns => (range.start.column, range.end.column),
    }
}

/// Что показать. При выделенном листе целиком это всё скрытое.
fn hidden(session: &SheetsSession, line: Line) -> Option<(u32, u32)> {
    let (first, last) = chosen(session, line);
    let sheet = session.selection().sheet;
    session.model().hidden_near(sheet, line.into(), first, last)
}

pub(super) fn transaction(
    session: &SheetsSession,
    action: LineAction,
) -> Result<SheetsTransaction, EditError> {
    let (book, sheet) = (session.model(), session.selection().sheet);
    match action {
        LineAction::Freeze => book.freeze(sheet, session.selection().range().start),
        LineAction::FreezeFirst(Line::Rows) => book.freeze(sheet, Cell::new(1, 0)),
        LineAction::FreezeFirst(Line::Columns) => book.freeze(sheet, Cell::new(0, 1)),
        LineAction::Unfreeze => book.freeze(sheet, Cell::default()),
        LineAction::Hide(line) => {
            let (first, last) = chosen(session, line);
            book.hide_lines(sheet, line.into(), first, last)
        }
        LineAction::Show(line) => {
            let (first, last) = hidden(session, line).ok_or(EditError::NothingHidden)?;
            book.show_lines(sheet, line.into(), first, last)
        }
    }
}

pub(super) fn is_available(session: &SheetsSession, action: LineAction) -> bool {
    let (book, selection) = (session.model(), session.selection());
    let frozen = book.layout(selection.sheet).map(|layout| layout.frozen);
    let frozen = frozen.unwrap_or_default();
    match action {
        LineAction::Freeze => {
            let at = selection.range().start;
            at != Cell::default() && at != frozen
        }
        LineAction::FreezeFirst(Line::Rows) => frozen != Cell::new(1, 0),
        LineAction::FreezeFirst(Line::Columns) => frozen != Cell::new(0, 1),
        LineAction::Unfreeze => frozen != Cell::default(),
        LineAction::Hide(line) => {
            // Выделенный целиком столбец содержит все строки листа: действие
            // относится к столбцам.
            let (first, last) = chosen(session, line);
            let limit = match line {
                Line::Rows => MAX_ROWS,
                Line::Columns => MAX_COLUMNS,
            };
            let hidden = book.hidden_lines(selection.sheet, line.into());
            last - first + 1 < limit && (first..=last).any(|index| !hidden.contains(&index))
        }
        LineAction::Show(line) => hidden(session, line).is_some(),
    }
}
