//! Объединение ячеек. Значение остаётся только у первой, поэтому потеря
//! остальных требует явного согласия.

use ro_calc::{CellKey, FormulaKind, Range, SheetId, Value};
use ro_i18n::Phrase;

use crate::border::CellBorders;
use crate::{Content, EditError, LockScope, Operation, Selection, SheetsTransaction, Workbook};

const MERGE: Phrase = Phrase::new("Объединение ячеек", "Merge cells");
const SPLIT: Phrase = Phrase::new("Разделение ячеек", "Split cells");
const PARTIAL: Phrase = Phrase::new(
    "объединённая область, которая выходит за выделение",
    "a merged area that extends beyond the selection",
);
const TABLE: Phrase = Phrase::new("таблица Excel", "an Excel table");
const ARRAY: Phrase = Phrase::new("формула массива", "an array formula");

impl Workbook {
    /// Объединяет выделение. Без `discard` отказывает, если данные есть не
    /// только в первой ячейке.
    pub fn merge(
        &self,
        selection: &Selection,
        discard: bool,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, range) = (selection.sheet, selection.range());
        crate::commands::limit(range)?;
        if range.is_single() {
            return Err(EditError::NothingToMerge);
        }
        self.check_merge(sheet, range)?;
        let first = CellKey::new(sheet, range.start);
        let mut lost = self.occupied(sheet, range);
        lost.retain(|key| *key != first);
        lost.sort_unstable_by_key(|key| (key.cell.row, key.cell.column));
        if let Some(key) = lost.first().filter(|_| !discard) {
            return Err(EditError::MergeLoses(self.address(*key)));
        }
        let mut operations: Vec<Operation> = lost
            .into_iter()
            .map(|key| Operation::SetCell {
                key,
                content: Content::Value(Value::Blank),
            })
            .collect();
        // Оформление первой ячейки занимает всю область, наружные границы
        // остаются у своих краёв.
        let shared = self.format(first);
        let cells = range.cells().map(|cell| {
            let own = self.format(CellKey::new(sheet, cell)).borders;
            let edges = [
                cell.column == range.start.column,
                cell.column == range.end.column,
                cell.row == range.start.row,
                cell.row == range.end.row,
            ];
            let borders: CellBorders =
                std::array::from_fn(|side| own[side].filter(|_| edges[side]));
            (cell, borders)
        });
        operations.extend(self.restyle_cells(sheet, cells, |borders, format| {
            *format = crate::CellFormat {
                borders: *borders,
                origin: format.origin,
                ..shared.clone()
            };
        }));
        let known = self.layout(sheet).into_iter();
        let known = known.flat_map(|layout| layout.merged.iter().copied());
        let mut merged: Vec<Range> = known
            .filter(|known| known.intersection(&range).is_none())
            .collect();
        merged.push(range);
        operations.push(Operation::SetMerged { sheet, merged });
        Ok(SheetsTransaction::new(MERGE, operations).select(Selection {
            sheet,
            active: range.start,
            anchor: range.end,
        }))
    }

    /// Разделяет все объединённые области, которых касается выделение.
    pub fn unmerge(&self, selection: &Selection) -> Result<SheetsTransaction, EditError> {
        let (sheet, range) = (selection.sheet, selection.range());
        if !self.has_merged(sheet, range) {
            return Err(EditError::NotMerged);
        }
        self.check_sheet(sheet)?;
        let known = self.layout(sheet).into_iter();
        let known = known.flat_map(|layout| layout.merged.iter().copied());
        let merged = known.filter(|known| known.intersection(&range).is_none());
        let operation = Operation::SetMerged {
            sheet,
            merged: merged.collect(),
        };
        Ok(SheetsTransaction::single(SPLIT, operation).select(*selection))
    }

    pub fn has_merged(&self, sheet: SheetId, range: Range) -> bool {
        self.layout(sheet).is_some_and(|layout| {
            let mut merged = layout.merged.iter();
            merged.any(|known| known.intersection(&range).is_some())
        })
    }

    /// Защита листа и сводная таблица запрещают объединение и в Excel.
    fn check_sheet(&self, sheet: SheetId) -> Result<(), EditError> {
        let mut locks = self.locks.iter();
        let lock = locks.find(|lock| lock.sheet == Some(sheet) && lock.scope == LockScope::Cells);
        match lock {
            Some(lock) => Err(EditError::Locked(lock.reason)),
            None => Ok(()),
        }
    }

    fn check_merge(&self, sheet: SheetId, range: Range) -> Result<(), EditError> {
        self.check_sheet(sheet)?;
        let touches = |known: &Range| known.intersection(&range).is_some();
        if let Some(layout) = self.layout(sheet) {
            let is_partial =
                |known: &&Range| touches(known) && known.intersection(&range) != Some(**known);
            if layout.merged.iter().any(|known| is_partial(&known)) {
                return Err(EditError::Locked(PARTIAL));
            }
            if layout
                .filter
                .as_ref()
                .is_some_and(|filter| touches(&filter.range))
            {
                return Err(EditError::Locked(crate::filter::ACTIVE));
            }
        }
        let mut tables = self.book.tables().iter();
        if tables.any(|table| table.sheet == sheet && touches(&table.range)) {
            return Err(EditError::Locked(TABLE));
        }
        let is_array = |key: &CellKey| {
            let view = self.book.view(*key);
            let kind = view.formula.as_ref().map(|formula| formula.kind);
            view.spilled_from.is_some() || matches!(kind, Some(FormulaKind::Array { .. }))
        };
        if self.occupied(sheet, range).iter().any(is_array) {
            return Err(EditError::Locked(ARRAY));
        }
        Ok(())
    }
}
