//! Закрепление областей, скрытие и показ строк и столбцов.

use std::collections::BTreeSet;

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, SheetId};
use ro_i18n::Phrase;

use crate::filter::ACTIVE;
use crate::{EditError, Operation, SheetsTransaction, Workbook};

/// Больше строк за одну правку скрыть нельзя: каждая записывается в файл.
const MAX_HIDDEN: u32 = 10_000;
/// Дальше закрепление не имеет смысла: до остальных ячеек не добраться.
const MAX_FROZEN: u32 = 1000;

const FREEZE: Phrase = Phrase::new("Закрепление областей", "Freeze panes");
const UNFREEZE: Phrase = Phrase::new("Снятие закрепления", "Unfreeze panes");
const HIDE_ROWS: Phrase = Phrase::new("Скрытие строк", "Hide rows");
const HIDE_COLUMNS: Phrase = Phrase::new("Скрытие столбцов", "Hide columns");
const SHOW_ROWS: Phrase = Phrase::new("Показ строк", "Show rows");
const SHOW_COLUMNS: Phrase = Phrase::new("Показ столбцов", "Show columns");

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum SheetLine {
    Rows,
    Columns,
}

impl SheetLine {
    fn count(self) -> u32 {
        match self {
            Self::Rows => MAX_ROWS,
            Self::Columns => MAX_COLUMNS,
        }
    }
}

impl Workbook {
    /// Закрепляет строки выше ячейки и столбцы левее неё. `A1` снимает
    /// закрепление.
    pub fn freeze(&self, sheet: SheetId, at: Cell) -> Result<SheetsTransaction, EditError> {
        if at.row > MAX_FROZEN || at.column > MAX_FROZEN {
            return Err(EditError::FrozenTooFar(MAX_FROZEN));
        }
        let label = match at == Cell::default() {
            true => UNFREEZE,
            false => FREEZE,
        };
        let operation = Operation::SetFrozen { sheet, frozen: at };
        Ok(SheetsTransaction::single(label, operation))
    }

    /// Скрывает строки или столбцы с `first` по `last`.
    pub fn hide_lines(
        &self,
        sheet: SheetId,
        line: SheetLine,
        first: u32,
        last: u32,
    ) -> Result<SheetsTransaction, EditError> {
        self.check_filtered(sheet, line, first, last)?;
        let mut hidden = self.hidden_lines(sheet, line).clone();
        let mut operations = Vec::new();
        let label = match line {
            SheetLine::Rows => {
                if last.saturating_sub(first) >= MAX_HIDDEN {
                    return Err(EditError::TooManyLines(MAX_HIDDEN));
                }
                HIDE_ROWS
            }
            SheetLine::Columns => {
                // Excel показывает столбец без записанной ширины нулевым, даже
                // когда его вернули. Поэтому ширина записывается сразу.
                operations = self.default_widths(sheet, first..=last, false);
                HIDE_COLUMNS
            }
        };
        hidden.extend(first..=last);
        if hidden.len() >= line.count() as usize {
            return Err(EditError::AllHidden);
        }
        operations.push(Operation::SetHiddenLines {
            sheet,
            line,
            hidden,
        });
        Ok(SheetsTransaction::new(label, operations))
    }

    /// Показывает скрытые вручную строки или столбцы. Строки, скрытые
    /// фильтром, возвращает только снятие фильтра.
    pub fn show_lines(
        &self,
        sheet: SheetId,
        line: SheetLine,
        first: u32,
        last: u32,
    ) -> Result<SheetsTransaction, EditError> {
        self.check_filtered(sheet, line, first, last)?;
        let mut hidden = self.hidden_lines(sheet, line).clone();
        let shown: Vec<u32> = hidden.range(first..=last).copied().collect();
        if shown.is_empty() {
            return Err(EditError::NothingHidden);
        }
        hidden.retain(|index| !(first..=last).contains(index));
        let (label, mut operations) = match line {
            SheetLine::Rows => {
                let heights = self.layout(sheet).map(|layout| &layout.heights);
                let flat = shown.iter().filter(|row| {
                    let height = heights.and_then(|heights| heights.get(row));
                    height.is_some_and(|height| *height <= 0.0)
                });
                let reset = flat.map(|row| Operation::SetHeight {
                    sheet,
                    row: *row,
                    height: None,
                });
                (SHOW_ROWS, reset.collect())
            }
            SheetLine::Columns => (SHOW_COLUMNS, self.default_widths(sheet, shown, true)),
        };
        operations.push(Operation::SetHiddenLines {
            sheet,
            line,
            hidden,
        });
        Ok(SheetsTransaction::new(label, operations))
    }

    /// Какие строки или столбцы вернёт показ для выделения. Если внутри
    /// скрытых нет, берутся соседние: так возвращают и самый первый столбец.
    pub fn hidden_near(
        &self,
        sheet: SheetId,
        line: SheetLine,
        first: u32,
        last: u32,
    ) -> Option<(u32, u32)> {
        let hidden = self.hidden_lines(sheet, line);
        if hidden.range(first..=last).next().is_some() {
            return Some((first, last));
        }
        let mut start = first;
        while start > 0 && hidden.contains(&(start - 1)) {
            start -= 1;
        }
        let mut end = last;
        while hidden.contains(&(end + 1)) {
            end += 1;
        }
        (start < first || end > last).then_some((start, end))
    }

    /// Скрытые вручную строки или столбцы листа.
    pub fn hidden_lines(&self, sheet: SheetId, line: SheetLine) -> &BTreeSet<u32> {
        static NONE: BTreeSet<u32> = BTreeSet::new();
        let found = match line {
            SheetLine::Rows => self.book.sheet(sheet).map(|sheet| &sheet.hidden_rows),
            SheetLine::Columns => self.layout(sheet).map(|layout| &layout.hidden_columns),
        };
        found.unwrap_or(&NONE)
    }

    /// Файл не различает строки, скрытые вручную и фильтром. Внутри
    /// отобранного диапазона смешивать их нельзя.
    fn check_filtered(
        &self,
        sheet: SheetId,
        line: SheetLine,
        first: u32,
        last: u32,
    ) -> Result<(), EditError> {
        if line == SheetLine::Columns {
            return Ok(());
        }
        let known = self.layout(sheet).and_then(|layout| layout.filter.as_ref());
        let rows = known.map(|filter| (filter.range.start.row, filter.range.end.row));
        // Границы нераспознанного фильтра видны только по скрытым строкам.
        let rows = rows.or_else(|| {
            let filtered = &self.book.sheet(sheet)?.filtered_rows;
            Some((*filtered.first()?, *filtered.last()?))
        });
        match rows {
            Some((start, end)) if first <= end && start <= last => Err(EditError::Locked(ACTIVE)),
            _ => Ok(()),
        }
    }

    /// Записывает обычную ширину столбцам, у которых её нет. С `flat` — и тем,
    /// у кого она нулевая.
    fn default_widths(
        &self,
        sheet: SheetId,
        columns: impl IntoIterator<Item = u32>,
        flat: bool,
    ) -> Vec<Operation> {
        let Some(layout) = self.layout(sheet) else {
            return Vec::new();
        };
        let usual = match layout.default_width > 0.0 {
            true => layout.default_width,
            false => crate::SheetLayout::new(sheet).default_width,
        };
        let columns = columns.into_iter();
        let missing = columns.filter(|column| match layout.widths.get(column) {
            Some(width) => flat && *width <= 0.0,
            None => true,
        });
        let widths = missing.map(|column| Operation::SetWidth {
            sheet,
            column,
            width: Some(usual),
        });
        widths.collect()
    }

    pub(crate) fn apply_frozen(
        &mut self,
        sheet: SheetId,
        frozen: Cell,
    ) -> Result<Operation, EditError> {
        let known = &mut self.sheet_layout(sheet)?.frozen;
        let frozen = std::mem::replace(known, frozen);
        Ok(Operation::SetFrozen { sheet, frozen })
    }

    pub(crate) fn apply_hidden(
        &mut self,
        sheet: SheetId,
        line: SheetLine,
        hidden: &BTreeSet<u32>,
    ) -> Result<Operation, EditError> {
        if hidden.last().is_some_and(|last| *last >= line.count()) {
            return Err(EditError::Book(ro_calc::BookError::OutOfSheet));
        }
        let layout = self.sheet_layout(sheet)?;
        let hidden = match line {
            SheetLine::Rows => self.book.replace_hidden_rows(sheet, hidden.clone()),
            SheetLine::Columns => std::mem::replace(&mut layout.hidden_columns, hidden.clone()),
        };
        Ok(Operation::SetHiddenLines {
            sheet,
            line,
            hidden,
        })
    }
}
