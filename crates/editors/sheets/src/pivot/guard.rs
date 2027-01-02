//! Как сводные уживаются с остальной книгой: применение, запрет ввода в их
//! ячейки и судьба источника.

use std::collections::HashSet;

use ro_calc::{Range, SheetId};

use super::{PIVOT_CELLS, PivotSource, PivotTable};
use crate::{EditError, Operation, Workbook};

impl Workbook {
    pub(crate) fn apply_pivots(
        &mut self,
        sheet: SheetId,
        pivots: &[PivotTable],
    ) -> Result<Operation, EditError> {
        let known = &mut self.sheet_layout(sheet)?.pivots;
        let pivots = std::mem::replace(known, pivots.to_vec());
        self.publish_pivots();
        Ok(Operation::SetPivots { sheet, pivots })
    }

    /// Есть ли в диапазоне ячейки сводной.
    pub(crate) fn has_pivot(&self, sheet: SheetId, range: Range) -> bool {
        let layout = self.layout(sheet).into_iter();
        let mut areas = layout.flat_map(|layout| layout.pivots.iter().flat_map(PivotTable::areas));
        areas.any(|area| area.intersection(&range).is_some())
    }

    /// Сводные, построенные по переименованной или убранной таблице, остаются
    /// при своих данных.
    pub(crate) fn follow_pivots(&self, mut operations: Vec<Operation>) -> Vec<Operation> {
        let mut changes = Vec::new();
        for operation in &operations {
            if let Operation::SetTable {
                name: Some(name),
                table,
                undo: None,
            } = operation
                && let Some(old) = self.book.table(name)
            {
                let new = table.as_ref().map(|table| table.table.name.clone());
                if new.as_deref() != Some(name) {
                    let cells = PivotSource::Cells {
                        sheet: old.sheet,
                        range: old.range,
                    };
                    changes.push((name.to_lowercase(), new.map_or(cells, PivotSource::Table)));
                }
            }
        }
        if changes.is_empty() {
            return operations;
        }
        for layout in &self.layouts {
            let mut pivots = layout.pivots.clone();
            for pivot in &mut pivots {
                if let PivotSource::Table(name) = &pivot.source
                    && let Some((_, new)) =
                        changes.iter().find(|(old, _)| *old == name.to_lowercase())
                {
                    pivot.source = new.clone();
                }
            }
            if pivots != layout.pivots {
                operations.push(Operation::SetPivots {
                    sheet: layout.id,
                    pivots,
                });
            }
        }
        operations
    }

    /// Ввод в ячейки сводной потерялся бы при обновлении.
    pub(crate) fn check_pivot_cells(&self, operations: &[Operation]) -> Result<(), EditError> {
        if self.pivots().next().is_none() {
            return Ok(());
        }
        let renewed: HashSet<SheetId> = operations
            .iter()
            .filter_map(|operation| match operation {
                Operation::SetPivots { sheet, .. } => Some(*sheet),
                _ => None,
            })
            .collect();
        for operation in operations {
            let is_touched = match operation {
                Operation::SetCell { key, .. } => {
                    !renewed.contains(&key.sheet) && self.pivot_at(*key).is_some()
                }
                Operation::SetMerged { sheet, merged } => {
                    // Свои объединения сводная меняет сама, чужие рядом с ней
                    // остаются доступны.
                    let known = self.layout(*sheet).map(|layout| layout.merged.as_slice());
                    let inside = |all: &[Range]| -> HashSet<Range> {
                        let all = all.iter().copied();
                        all.filter(|range| self.has_pivot(*sheet, *range)).collect()
                    };
                    !renewed.contains(sheet) && inside(merged) != inside(known.unwrap_or_default())
                }
                _ => false,
            };
            if is_touched {
                return Err(EditError::Locked(PIVOT_CELLS));
            }
        }
        Ok(())
    }
}
