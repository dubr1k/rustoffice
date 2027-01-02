//! Одновременная правка: как операция меняется, если другой участник успел
//! поправить ту же книгу.

mod sets;
mod sheets;
mod structure;

use ro_calc::{Cell, CellKey, SheetId};
use ro_session::{Carried, Concurrent, Lane, Order, Step};

use crate::{Content, Operation, Selection, SheetVisibility, StyleId, Workbook, places};
use structure::Change;

type Edit = Step<Operation>;

impl Concurrent for Workbook {
    fn carry(&self, own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
        if let Operation::DetachSheet { sheet, .. } = &over.forward
            && sheet_of(&own.forward) == Some(*sheet)
        {
            return Carried::removed();
        }
        if let Some(carried) = formats(own, over, order) {
            return carried;
        }
        // Отмена хранит прежнее состояние целиком и стёрла бы чужую правку.
        let fresh = match undoing(own, over) {
            Undoing::Plain => None,
            Undoing::Fresh(operation) => Some(Edit {
                forward: operation,
                back: own.back.clone(),
            }),
            Undoing::Lost => return Carried::rejected(),
        };
        let carried = carry(fresh.as_ref().unwrap_or(own), over, order);
        match (carried, fresh) {
            (Carried::Same, Some(own)) => Carried::one(own.forward),
            (carried, _) => carried,
        }
    }

    fn follow(&self, selection: &Selection, over: &Edit) -> Option<Selection> {
        match &over.forward {
            Operation::Restructure { sheet, edit, .. } if *sheet == selection.sheet => {
                let (at, _) = edit.span();
                let moved = |cell: Cell| {
                    edit.cell(cell).unwrap_or(match edit.is_rows() {
                        true => Cell::new(at, cell.column),
                        false => Cell::new(cell.row, at),
                    })
                };
                let next = Selection {
                    active: moved(selection.active),
                    anchor: moved(selection.anchor),
                    ..*selection
                };
                (next != *selection).then_some(next)
            }
            Operation::DetachSheet { sheet, .. } | Operation::SetVisibility { sheet, .. }
                if *sheet == selection.sheet =>
            {
                let is_visible =
                    |own: &&crate::SheetLayout| own.visibility == SheetVisibility::Visible;
                if self.layout(*sheet).as_ref().is_some_and(is_visible) {
                    return None;
                }
                let next = self.layouts.iter().find(is_visible)?;
                Some(Selection::cell(CellKey::new(next.id, Cell::default())))
            }
            _ => None,
        }
    }

    fn is_gone(&self, selection: &Selection, over: &Edit) -> bool {
        match &over.forward {
            Operation::Restructure { sheet, edit, .. } => {
                *sheet == selection.sheet && edit.cell(selection.active).is_none()
            }
            Operation::DetachSheet { sheet, .. } => *sheet == selection.sheet,
            _ => false,
        }
    }

    fn take_lane(&mut self, lane: Lane) {
        self.lane = lane;
        self.book.number_sheets(lane.range());
    }
}

fn carry(own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
    use Operation as O;
    if let Some(change) = Change::of(over)
        && let Some(carried) = change.carry(own, order)
    {
        return carried;
    }
    if let Some(carried) = sheets::carry(own, over, order) {
        return carried;
    }
    match (&own.forward, &over.forward) {
        (
            mine,
            O::SortRows {
                sheet,
                range,
                order,
                ..
            },
        ) if sheet_of(mine) == Some(*sheet) => sorted(mine, *range, &places(order)),
        (O::SetCell { key: a, .. }, O::SetCell { key: b, .. })
        | (O::SetStyle { key: a, .. }, O::SetStyle { key: b, .. })
            if a == b =>
        {
            written(own, over, order)
        }
        (
            O::SetWidth {
                sheet: a,
                column: x,
                ..
            },
            O::SetWidth {
                sheet: b,
                column: y,
                ..
            },
        )
        | (
            O::SetHeight {
                sheet: a, row: x, ..
            },
            O::SetHeight {
                sheet: b, row: y, ..
            },
        ) if a == b && x == y => written(own, over, order),
        (O::RestoreCells { cells, now, seed }, O::SetCell { key, .. })
            if cells.iter().any(|(known, _)| known == key) =>
        {
            let left = cells.iter().filter(|(known, _)| known != key);
            Carried::one(O::RestoreCells {
                cells: left.cloned().collect(),
                now: *now,
                seed: *seed,
            })
        }
        // Скрытые строки посчитаны по прежним значениям.
        (O::Filter(change), O::SetCell { key, .. }) if change.reads(*key) => Carried::rejected(),
        (O::Filter(mine), O::Filter(theirs)) if mine.sheet == theirs.sheet => {
            match mine == theirs {
                true => Carried::none(),
                false => Carried::rejected(),
            }
        }
        (
            O::SetName {
                name: a, scope: x, ..
            },
            O::SetName {
                name: b, scope: y, ..
            },
        ) if x == y && a.eq_ignore_ascii_case(b) => written(own, over, order),
        (O::SetTable { name: a, .. }, O::SetTable { name: b, .. }) if a == b && a.is_some() => {
            match own.forward == over.forward {
                true => Carried::none(),
                false => Carried::rejected(),
            }
        }
        _ => sets::carry(own, over, order),
    }
}

/// Побеждает более поздняя запись. Отмена прежней записи не должна
/// стереть то, что после неё записал другой участник.
fn written(own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
    match order == Order::First || own.forward == over.forward {
        true => Carried::none(),
        false => Carried::over(own.forward.clone()),
    }
}

/// Номера форматов идут подряд, поэтому чужой новый сдвигает свои.
fn formats(own: &Edit, over: &Edit, order: Order) -> Option<Carried<Operation>> {
    use Operation as O;
    let shift = |style: StyleId| match &over.forward {
        O::AddFormat { at, .. } if style >= *at => Some(StyleId(style.0 + 1)),
        O::DropFormat { at } if style == *at => None,
        O::DropFormat { at } if style > *at => Some(StyleId(style.0 - 1)),
        _ => Some(style),
    };
    if !matches!(over.forward, O::AddFormat { .. } | O::DropFormat { .. }) {
        return None;
    }
    Some(match &own.forward {
        O::SetStyle {
            key,
            style: Some(style),
        } => match shift(*style) {
            Some(moved) if moved == *style => Carried::Same,
            Some(moved) => Carried::one(O::SetStyle {
                key: *key,
                style: Some(moved),
            }),
            None => Carried::rejected(),
        },
        O::AddFormat { at, format } => {
            let next = match &over.forward {
                // Номер достаётся тому, чья правка в общем порядке раньше.
                O::AddFormat { at: theirs, .. } => {
                    let is_later = at > theirs || at == theirs && order == Order::Second;
                    StyleId(at.0 + u32::from(is_later))
                }
                O::DropFormat { at: theirs } if at > theirs => StyleId(at.0 - 1),
                _ => *at,
            };
            if next == *at {
                return Some(Carried::Same);
            }
            Carried::one(O::AddFormat {
                at: next,
                format: format.clone(),
            })
        }
        // Формат за удаляемым уже есть: лишний останется без дела.
        O::DropFormat { .. } => Carried::none(),
        _ => Carried::Same,
    })
}

enum Undoing {
    /// Чужая правка прежнему состоянию не мешает.
    Plain,
    /// Та же правка как новая, без возврата прежнего состояния.
    Fresh(Operation),
    Lost,
}

fn undoing(own: &Edit, over: &Edit) -> Undoing {
    use Operation as O;
    let holds = |cells: &ro_calc::Displaced| match &over.forward {
        O::SetCell { key, .. } => cells.holds(*key),
        O::SetWidth { .. }
        | O::SetHeight { .. }
        | O::SetStyle { .. }
        | O::SetHiddenLines { .. }
        | O::SetProperties(_)
        | O::SetMacros(_)
        | O::SetSources(_)
        | O::SetCube(_)
        | O::SetVisibility { .. }
        | O::ProtectSheet { .. }
        | O::ProtectStructure(_)
        | O::SetBookLinks(_)
        | O::Calculate { .. }
        | O::RestoreCells { .. } => false,
        _ => true,
    };
    let is_structural = matches!(
        over.forward,
        O::Restructure { .. }
            | O::SortRows { .. }
            | O::RenameSheet { .. }
            | O::AttachSheet(_)
            | O::DetachSheet { .. }
            | O::MoveSheet { .. }
    );
    match &own.forward {
        O::Restructure {
            sheet,
            edit,
            undo: Some(undo),
        } if holds(&undo.cells) => match edit.is_insertion() {
            // Удалённое содержимое поверх чужих правок уже не вернуть.
            true => Undoing::Lost,
            false => Undoing::Fresh(O::Restructure {
                sheet: *sheet,
                edit: *edit,
                undo: None,
            }),
        },
        O::RenameSheet {
            sheet,
            name,
            undo: Some(undo),
        } if holds(&undo.cells) => Undoing::Fresh(O::RenameSheet {
            sheet: *sheet,
            name: name.clone(),
            undo: None,
        }),
        O::SortRows {
            sheet,
            range,
            order,
            undo: Some(_),
        } => {
            let is_touched = match &over.forward {
                O::SetCell { key, .. } | O::SetStyle { key, .. } => {
                    key.sheet == *sheet && range.contains(key.cell)
                }
                O::SetLinks { sheet: other, .. } | O::SetComments { sheet: other, .. } => {
                    other == sheet
                }
                _ => is_structural,
            };
            match is_touched {
                true => Undoing::Fresh(O::SortRows {
                    sheet: *sheet,
                    range: *range,
                    order: order.clone(),
                    undo: None,
                }),
                false => Undoing::Plain,
            }
        }
        O::DetachSheet {
            sheet,
            is_undo: true,
        } if is_structural || matches!(over.forward, O::SetCell { .. }) => {
            Undoing::Fresh(O::DetachSheet {
                sheet: *sheet,
                is_undo: false,
            })
        }
        O::MoveSheet {
            sheet,
            to,
            is_undo: true,
        } if is_structural => Undoing::Fresh(O::MoveSheet {
            sheet: *sheet,
            to: *to,
            is_undo: false,
        }),
        O::AttachSheet(content) if content.returns() && holds(content.displaced()) => Undoing::Lost,
        O::SetTable { undo: Some(_), .. }
            if is_structural || matches!(over.forward, O::SetTable { .. }) =>
        {
            Undoing::Lost
        }
        _ => Undoing::Plain,
    }
}

/// Лист, без которого операция не имеет смысла.
fn sheet_of(operation: &Operation) -> Option<SheetId> {
    use Operation as O;
    Some(match operation {
        O::SetCell { key, .. } | O::SetStyle { key, .. } => key.sheet,
        O::SetWidth { sheet, .. }
        | O::SetHeight { sheet, .. }
        | O::SetMerged { sheet, .. }
        | O::SetRules { sheet, .. }
        | O::SetValidations { sheet, .. }
        | O::SetLinks { sheet, .. }
        | O::SetComments { sheet, .. }
        | O::SetPictures { sheet, .. }
        | O::SetFigures { sheet, .. }
        | O::SetCharts { sheet, .. }
        | O::SetPivots { sheet, .. }
        | O::SetSlicers { sheet, .. }
        | O::Restructure { sheet, .. }
        | O::SortRows { sheet, .. }
        | O::RenameSheet { sheet, .. }
        | O::DetachSheet { sheet, .. }
        | O::MoveSheet { sheet, .. }
        | O::SetVisibility { sheet, .. }
        | O::SetFrozen { sheet, .. }
        | O::SetPrint { sheet, .. }
        | O::ProtectSheet { sheet, .. }
        | O::SetScenarios { sheet, .. }
        | O::SetHiddenLines { sheet, .. } => *sheet,
        O::Filter(change) => change.sheet,
        O::SetTable {
            table: Some(own), ..
        } => own.table.sheet,
        O::SetName {
            scope: Some(sheet), ..
        } => *sheet,
        O::SetTable { .. }
        | O::SetName { .. }
        | O::AddFormat { .. }
        | O::DropFormat { .. }
        | O::SetProperties(_)
        | O::SetMacros(_)
        | O::SetSources(_)
        | O::SetCube(_)
        | O::AttachSheet(_)
        | O::SetBookLinks(_)
        | O::ProtectStructure(_)
        | O::Calculate { .. }
        | O::RestoreCells { .. } => return None,
    })
}

/// Правка листа, строки которого другой участник отсортировал.
fn sorted(own: &Operation, area: ro_calc::Range, places: &[u32]) -> Carried<Operation> {
    use Operation as O;
    let moved = |cell: Cell| match area.contains(cell) {
        true => {
            let row = (cell.row - area.start.row) as usize;
            Cell::new(area.start.row + places[row], cell.column)
        }
        false => cell,
    };
    match own {
        O::SetCell { key, content } => {
            let cell = moved(key.cell);
            if cell == key.cell {
                return Carried::Same;
            }
            let rows = i64::from(cell.row) - i64::from(key.cell.row);
            let content = match content {
                Content::Value(value) => Content::Value(value.clone()),
                Content::Formula(formula) if formula.can_shift(rows) => {
                    Content::Formula(formula.offset(rows, 0).into())
                }
                Content::Formula(_) => return Carried::rejected(),
                Content::Stored(stored) => {
                    let part = |cell: Cell| {
                        let row = u32::try_from(i64::from(cell.row) + rows).ok()?;
                        Some(Cell::new(row, cell.column))
                    };
                    let stored = stored.clone();
                    Content::Stored(stored.moved(part, |formula| formula.offset(rows, 0)))
                }
            };
            Carried::one(O::SetCell {
                key: CellKey::new(key.sheet, cell),
                content,
            })
        }
        O::SetStyle { key, style } if moved(key.cell) != key.cell => Carried::one(O::SetStyle {
            key: CellKey::new(key.sheet, moved(key.cell)),
            style: *style,
        }),
        O::SetLinks { sheet, links } => Carried::one(O::SetLinks {
            sheet: *sheet,
            links: crate::link::reorder(links, area, places),
        }),
        O::SetComments { sheet, comments } => Carried::one(O::SetComments {
            sheet: *sheet,
            comments: crate::comment::reorder(comments, area, places),
        }),
        O::Restructure { edit, .. } if edit.is_rows() => {
            let (at, count) = edit.span();
            let is_apart = at > area.end.row || at + count <= area.start.row;
            match is_apart || edit.is_insertion() {
                true => Carried::Same,
                // Удалить нужно было другие строки.
                false => Carried::rejected(),
            }
        }
        O::SortRows { range, .. } if range.intersection(&area).is_some() => Carried::rejected(),
        O::SetMerged { .. } | O::Filter(_) => Carried::rejected(),
        _ => Carried::Same,
    }
}
