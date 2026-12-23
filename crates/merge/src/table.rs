//! Таблица рассылки: первая строка — названия столбцов.

use ro_calc::{Cell, CellKey, Range};
use ro_documents::OpenDocument;
use ro_i18n::Language;
use ro_writer::MergeRecord;

use crate::MergeError;

/// Больше столбцов в списке получателей не бывает.
const MAX_COLUMNS: u32 = 1000;
/// Строк читается с запасом: пустые потом отбрасываются.
const MAX_ROWS: u32 = 100_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Table {
    pub columns: Vec<String>,
    /// Значения, какими их показывает книга.
    pub rows: Vec<Vec<String>>,
}

impl Table {
    /// Читает лист или диапазон книги: `Клиенты` или `Клиенты!A1:D20`. Без
    /// адреса берётся первый видимый лист.
    pub fn read(
        document: &OpenDocument,
        at: Option<&str>,
        language: Language,
    ) -> Result<Self, MergeError> {
        let OpenDocument::Sheets(opened) = document else {
            return Err(MergeError::NotTable);
        };
        let book = opened.session.model();
        let first = book.first_sheet().ok_or(MergeError::Empty)?;
        let whole = |id| {
            let sheet = book.book.sheet(id)?;
            Some((id, Range::new(Cell::default(), sheet.extent())))
        };
        let found = match at.map(str::trim).filter(|at| !at.is_empty()) {
            None => whole(first),
            Some(at) => book.parse_range(at, first).or_else(|| {
                let name = at.trim_end_matches('!').trim_matches('\'');
                let sheet = book.book.sheet_by_name(&name.replace("''", "'"))?;
                whole(sheet.id)
            }),
        };
        let unknown = || MergeError::Address(at.unwrap_or_default().to_owned());
        let (sheet, range) = found.ok_or_else(unknown)?;
        // Ссылка на целый столбец кончается вместе с данными.
        let (_, used) = whole(sheet).ok_or_else(unknown)?;
        let last_row = range.end.row.min(used.end.row);
        let last_column = range.end.column.min(used.end.column);
        if last_row < range.start.row || last_column < range.start.column {
            return Err(MergeError::Empty);
        }
        let is_large =
            last_row - range.start.row > MAX_ROWS || last_column - range.start.column > MAX_COLUMNS;
        if is_large {
            return Err(MergeError::Size);
        }
        let read = |row: u32| -> Vec<String> {
            let columns = range.start.column..=last_column;
            columns
                .map(|column| {
                    let cell = Cell { row, column };
                    book.shown(CellKey { sheet, cell }, language).text
                })
                .collect()
        };
        let names = read(range.start.row).into_iter();
        let columns: Vec<String> = names.map(|name| name.trim().to_owned()).collect();
        if columns.iter().all(String::is_empty) {
            return Err(MergeError::Empty);
        }
        let rows = (range.start.row + 1..=last_row).map(read);
        let rows = rows.filter(|row| row.iter().any(|value| !value.trim().is_empty()));
        Ok(Self {
            columns,
            rows: rows.collect(),
        })
    }

    pub fn has(&self, name: &str) -> bool {
        let name = name.to_lowercase();
        self.columns.iter().any(|own| own.to_lowercase() == name)
    }

    /// Строка по номеру с нуля. Из столбцов с одним названием берётся первый.
    pub fn record(&self, index: usize) -> MergeRecord {
        let mut output = MergeRecord::new();
        let values = self.rows.get(index).into_iter().flatten();
        for (name, value) in self.columns.iter().zip(values) {
            if !name.is_empty() {
                let known = output.entry(name.to_lowercase());
                known.or_insert_with(|| value.clone());
            }
        }
        output
    }
}
