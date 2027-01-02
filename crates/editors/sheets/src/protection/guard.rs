//! Проверка правки до применения. Её проходят ввод, вставка, команды CLI и MCP
//! и предложения ИИ, поэтому обойти защиту нельзя ни одним из путей.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, CellKey, MAX_COLUMNS, MAX_ROWS, Range, SheetId};
use ro_i18n::Phrase;

use super::{STRUCTURE, SheetRight};
use crate::{CellFormat, EditError, Operation, SheetLine, StyleId, Workbook};

pub(super) const CELLS: Phrase = Phrase::new("правка закрытых ячеек", "editing locked cells");
const MERGE: Phrase = Phrase::new("объединение ячеек", "merging cells");
const VALIDATION: Phrase = Phrase::new("проверка данных", "data validation");
const TABLES: Phrase = Phrase::new("таблицы Excel", "Excel tables");
const DELETE: Phrase = Phrase::new("удаление листа", "deleting the sheet");
const LOCKING: Phrase = Phrase::new("защита отдельных ячеек", "locking of single cells");

/// Больше ячеек по одной не проверяем: такой участок считается закрытым.
const MAX_CHECKED: u64 = 1_000_000;

/// Группа операций, которую проверяют целиком.
struct Group<'a> {
    book: &'a Workbook,
    operations: &'a [Operation],
    added: Vec<&'a CellFormat>,
    /// Строки или столбцы, вставленные прямо перед этой группой.
    inserted: Option<(SheetId, StructureEdit)>,
}

/// После этих операций адреса и права уже другие.
fn is_turn(operation: &Operation) -> bool {
    matches!(
        operation,
        Operation::ProtectSheet { .. }
            | Operation::ProtectStructure(_)
            | Operation::Restructure { .. }
            | Operation::SortRows { .. }
            | Operation::AttachSheet(_)
            | Operation::DetachSheet { .. }
    )
}

impl Workbook {
    /// Разрешает ли защита эти операции. Список может сам её снять или поставить.
    pub(crate) fn check_protection(&self, operations: &[Operation]) -> Result<(), EditError> {
        let has_sheets = self.layouts.iter().any(|own| own.protection.is_some());
        let sets = |operation: &Operation| {
            matches!(
                operation,
                Operation::ProtectSheet { .. } | Operation::ProtectStructure(_)
            )
        };
        if !has_sheets && self.protection.is_none() && !operations.iter().any(sets) {
            return Ok(());
        }
        let mut parts = operations.split_inclusive(is_turn).peekable();
        let mut known: Option<Workbook> = None;
        let mut inserted = None;
        while let Some(part) = parts.next() {
            let book = known.as_ref().unwrap_or(self);
            book.check_part(part, inserted)?;
            inserted = match part.last() {
                Some(Operation::Restructure { sheet, edit, .. }) if edit.is_insertion() => {
                    Some((*sheet, *edit))
                }
                _ => None,
            };
            if parts.peek().is_some() {
                let mut next = match known.take() {
                    Some(book) => book,
                    None => self.clone(),
                };
                for operation in part {
                    ro_session::Model::apply(&mut next, operation)?;
                }
                known = Some(next);
            }
        }
        Ok(())
    }

    fn check_part(
        &self,
        operations: &[Operation],
        inserted: Option<(SheetId, StructureEdit)>,
    ) -> Result<(), EditError> {
        let added = operations.iter().filter_map(|operation| match operation {
            Operation::AddFormat { format, .. } => Some(&**format),
            _ => None,
        });
        let group = Group {
            book: self,
            operations,
            added: added.collect(),
            inserted,
        };
        operations.iter().try_for_each(|own| group.check(own))
    }

    /// Есть ли в области закрытая ячейка.
    fn has_locked(&self, sheet: SheetId, range: Range) -> bool {
        let count = |from: u32, to: u32| u64::from(to.saturating_sub(from)) + 1;
        let rows = count(range.start.row, range.end.row);
        let columns = count(range.start.column, range.end.column);
        rows * columns > MAX_CHECKED
            || range
                .cells()
                .any(|cell| self.format(CellKey::new(sheet, cell)).is_locked)
    }
}

impl Group<'_> {
    fn format(&self, style: StyleId) -> Option<&CellFormat> {
        let index = style.0 as usize;
        let known = &self.book.formats;
        known.get(index).or_else(|| {
            let index = index.checked_sub(known.len())?;
            self.added.get(index).copied()
        })
    }

    fn need(&self, sheet: SheetId, right: SheetRight) -> Result<(), EditError> {
        match self.book.is_allowed(sheet, right) {
            true => Ok(()),
            false => Err(EditError::Protected(right.label())),
        }
    }

    /// Действие, которого защищённый лист не разрешает никогда.
    fn never(&self, sheet: SheetId, what: Phrase) -> Result<(), EditError> {
        match self.book.protection(sheet) {
            Some(_) => Err(EditError::Protected(what)),
            None => Ok(()),
        }
    }

    fn structure(&self) -> Result<(), EditError> {
        match self.book.protection {
            Some(_) => Err(EditError::Locked(STRUCTURE)),
            None => Ok(()),
        }
    }

    /// Вставленные строки и столбцы перенимают вид соседей.
    fn is_new(&self, sheet: SheetId, row: Option<u32>, column: Option<u32>) -> bool {
        let Some((_, edit)) = self.inserted.filter(|(home, _)| *home == sheet) else {
            return false;
        };
        let (at, count) = edit.span();
        let line = if edit.is_rows() { row } else { column };
        line.is_some_and(|line| line >= at && line - at < count)
    }

    /// Пишет ли эту ячейку сама сводная: у неё своё разрешение.
    fn is_pivot(&self, key: CellKey) -> bool {
        if !self.book.is_allowed(key.sheet, SheetRight::Pivots) {
            return false;
        }
        let mut new = self.operations.iter().filter_map(|own| match own {
            Operation::SetPivots { sheet, pivots } if *sheet == key.sheet => Some(pivots),
            _ => None,
        });
        new.any(|pivots| {
            let covers = |own: &crate::PivotTable| own.contains(key.cell);
            pivots.iter().any(covers) || self.book.pivot_at(key).is_some()
        })
    }

    fn style(&self, key: CellKey, style: Option<StyleId>) -> Result<(), EditError> {
        if self.is_new(key.sheet, Some(key.cell.row), Some(key.cell.column)) || self.is_pivot(key) {
            return Ok(());
        }
        let before = self.book.format(key);
        let after = match style {
            Some(style) => self.format(style),
            None => {
                let layout = self.book.layout(key.sheet);
                layout.and_then(|layout| self.format(layout.inherited(key.cell)))
            }
        };
        let Some(after) = after else {
            // Незнакомый номер отклонит само применение.
            return Ok(());
        };
        if (before.is_locked, before.hides_formula) != (after.is_locked, after.hides_formula) {
            return Err(EditError::Protected(LOCKING));
        }
        // Дата или процент, набранные в открытой ячейке, меняют её числовой вид.
        let is_entry = !before.is_locked
            && *after
                == CellFormat {
                    number: after.number.clone(),
                    origin: after.origin,
                    ..before.clone()
                };
        match is_entry {
            true => Ok(()),
            false => self.need(key.sheet, SheetRight::FormatCells),
        }
    }

    fn restructure(&self, sheet: SheetId, edit: StructureEdit) -> Result<(), EditError> {
        self.need(
            sheet,
            match (edit.is_insertion(), edit.is_rows()) {
                (true, true) => SheetRight::InsertRows,
                (true, false) => SheetRight::InsertColumns,
                (false, true) => SheetRight::DeleteRows,
                (false, false) => SheetRight::DeleteColumns,
            },
        )?;
        if edit.is_insertion() || self.book.protection(sheet).is_none() {
            return Ok(());
        }
        // Excel удаляет только строки и столбцы без закрытых ячеек.
        let (at, count) = edit.span();
        let last = at.saturating_add(count.saturating_sub(1));
        let range = match edit.is_rows() {
            true => Range::new(Cell::new(at, 0), Cell::new(last, MAX_COLUMNS - 1)),
            false => Range::new(Cell::new(0, at), Cell::new(MAX_ROWS - 1, last)),
        };
        self.unlocked(sheet, range)
    }

    fn unlocked(&self, sheet: SheetId, range: Range) -> Result<(), EditError> {
        match self.book.protection(sheet).is_some() && self.lines_locked(sheet, range) {
            true => Err(EditError::Protected(CELLS)),
            false => Ok(()),
        }
    }

    /// Целый столбец по ячейкам не обойти: хватает его стиля и своих ячеек.
    fn lines_locked(&self, sheet: SheetId, range: Range) -> bool {
        let is_column = range.start.row == 0 && range.end.row == MAX_ROWS - 1;
        let Some(layout) = self.book.layout(sheet).filter(|_| is_column) else {
            return self.book.has_locked(sheet, range);
        };
        let is_locked = |style: &StyleId| self.format(*style).is_none_or(|own| own.is_locked);
        let columns = range.start.column..=range.end.column;
        let mut own = layout.styles.iter();
        !columns.into_iter().all(|column| {
            let style = layout.column_styles.get(&column);
            style.is_some_and(|style| !is_locked(style))
        }) || layout.row_styles.values().any(is_locked)
            || own.any(|(cell, style)| range.contains(*cell) && is_locked(style))
    }

    fn check(&self, operation: &Operation) -> Result<(), EditError> {
        match operation {
            Operation::SetCell { key, .. } => match self.is_pivot(*key) {
                true => Ok(()),
                false => self.book.check_cell(*key),
            },
            Operation::SetStyle { key, style } => self.style(*key, *style),
            Operation::SetWidth { sheet, column, .. }
                if !self.is_new(*sheet, None, Some(*column)) =>
            {
                self.need(*sheet, SheetRight::FormatColumns)
            }
            Operation::SetHeight { sheet, row, .. } if !self.is_new(*sheet, Some(*row), None) => {
                self.need(*sheet, SheetRight::FormatRows)
            }
            Operation::SetHiddenLines { sheet, line, .. } => match line {
                SheetLine::Rows => self.need(*sheet, SheetRight::FormatRows),
                SheetLine::Columns => self.need(*sheet, SheetRight::FormatColumns),
            },
            Operation::SetMerged { sheet, .. } => self.never(*sheet, MERGE),
            Operation::SetRules { sheet, .. } => self.need(*sheet, SheetRight::FormatCells),
            Operation::SetValidations { sheet, .. } => self.never(*sheet, VALIDATION),
            Operation::SetLinks { sheet, .. } => self.need(*sheet, SheetRight::InsertLinks),
            Operation::SetComments { sheet, .. }
            | Operation::SetPictures { sheet, .. }
            | Operation::SetFigures { sheet, .. }
            | Operation::SetCharts { sheet, .. }
            | Operation::SetSlicers { sheet, .. } => self.need(*sheet, SheetRight::Objects),
            Operation::SetTable { name, table, .. } => {
                let known = name.as_deref().and_then(|name| self.book.table(name));
                let homes = [
                    known.map(|own| own.table.sheet),
                    table.as_ref().map(|own| own.table.sheet),
                ];
                let mut homes = homes.into_iter().flatten();
                homes.try_for_each(|sheet| self.never(sheet, TABLES))
            }
            Operation::SetPivots { sheet, .. } => self.need(*sheet, SheetRight::Pivots),
            Operation::SetScenarios { sheet, .. } => self.need(*sheet, SheetRight::Scenarios),
            Operation::Restructure { sheet, edit, .. } => self.restructure(*sheet, *edit),
            Operation::SortRows { sheet, range, .. } => {
                self.need(*sheet, SheetRight::Sort)?;
                self.unlocked(*sheet, *range)
            }
            Operation::Filter(change) => self.need(change.sheet, SheetRight::Filter),
            Operation::DetachSheet { sheet, .. } => {
                self.structure()?;
                self.never(*sheet, DELETE)
            }
            Operation::RenameSheet { .. }
            | Operation::AttachSheet(_)
            | Operation::MoveSheet { .. }
            | Operation::SetVisibility { .. } => self.structure(),
            Operation::SetWidth { .. }
            | Operation::SetHeight { .. }
            | Operation::AddFormat { .. }
            | Operation::DropFormat { .. }
            | Operation::SetProperties(_)
            | Operation::SetMacros(_)
            | Operation::SetSources(_)
            | Operation::SetCube(_)
            | Operation::SetName { .. }
            | Operation::SetFrozen { .. }
            | Operation::SetBookLinks(_)
            | Operation::SetPrint { .. }
            | Operation::Calculate { .. }
            | Operation::RestoreCells { .. }
            | Operation::ProtectSheet { .. }
            | Operation::ProtectStructure(_) => Ok(()),
        }
    }
}
