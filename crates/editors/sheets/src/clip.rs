//! Скопированные ячейки. В той же книге вставка сохраняет формулы, числовые
//! форматы и объединения: относительные ссылки сдвигаются, как в Excel.

use std::sync::Arc;

use ro_calc::{Cell, CellKey, Formula, MAX_COLUMNS, MAX_ROWS, Range, Value};
use ro_i18n::Phrase;

use crate::commands::limit;
use crate::{CellFormat, Content, EditError, Operation, Selection, SheetsTransaction, Workbook};

const LABEL: Phrase = Phrase::new("Вставка", "Paste");

/// Снимок диапазона. Правка исходных ячеек его не меняет.
#[derive(Debug, Clone)]
pub struct CellClip {
    range: Range,
    cells: Vec<Clipped>,
    formats: Vec<CellFormat>,
    /// Объединения относительно левой верхней ячейки.
    merged: Vec<Range>,
    /// Ячейки вырезаны: их формулы переезжают без изменений.
    is_cut: bool,
}

impl CellClip {
    pub fn cut(mut self) -> Self {
        self.is_cut = true;
        self
    }
}

#[derive(Debug, Clone)]
struct Clipped {
    row: u32,
    column: u32,
    value: Value,
    formula: Option<Arc<Formula>>,
    format: usize,
}

impl Workbook {
    /// Копирует выделение. `None` — оно слишком велико.
    pub fn clip(&self, selection: &Selection) -> Option<CellClip> {
        let (sheet, range) = (selection.sheet, selection.range());
        // Целые строки и столбцы копируются до последней занятой ячейки.
        let extent = self.book.sheet(sheet)?.extent();
        let end = Cell::new(
            range.end.row.min(extent.row.max(range.start.row)),
            range.end.column.min(extent.column.max(range.start.column)),
        );
        let range = Range::new(range.start, end);
        limit(range).ok()?;
        let mut formats: Vec<CellFormat> = Vec::new();
        let mut known: Vec<(crate::StyleId, usize)> = Vec::new();
        let mut cells = Vec::new();
        for cell in range.cells() {
            let key = CellKey::new(sheet, cell);
            let view = self.book.view(key);
            let style = self.style(key);
            let format = match known.iter().find(|(own, _)| *own == style) {
                Some((_, format)) => *format,
                None => {
                    formats.push(self.format(key).clone());
                    known.push((style, formats.len() - 1));
                    formats.len() - 1
                }
            };
            // Разлив посчитает формула, которая его дала.
            let is_spilled = view.spilled_from.is_some_and(|from| range.contains(from));
            cells.push(Clipped {
                row: cell.row - range.start.row,
                column: cell.column - range.start.column,
                value: match is_spilled {
                    true => Value::Blank,
                    false => view.value.clone(),
                },
                formula: view.formula.clone(),
                format,
            });
        }
        let layout = self.layout(sheet).into_iter();
        let inside = layout
            .flat_map(|layout| layout.merged.iter().copied())
            .filter(|known| range.contains(known.start) && range.contains(known.end));
        let near =
            |cell: Cell| Cell::new(cell.row - range.start.row, cell.column - range.start.column);
        let merged = inside.map(|known| Range::new(near(known.start), near(known.end)));
        Some(CellClip {
            range,
            cells,
            formats,
            merged: merged.collect(),
            is_cut: false,
        })
    }

    /// Вставляет снимок с левой верхней ячейки выделения. Выделение, которое
    /// делится на размер снимка без остатка, заполняется повторами.
    pub fn paste_clip(
        &self,
        clip: &CellClip,
        selection: &Selection,
    ) -> Result<SheetsTransaction, EditError> {
        let (sheet, target) = (selection.sheet, selection.range());
        let (rows, columns) = (clip.range.rows(), clip.range.columns());
        let fit = |wanted: u32, own: u32| {
            if wanted.is_multiple_of(own) {
                wanted
            } else {
                own
            }
        };
        let height = fit(target.rows(), rows).min(MAX_ROWS - target.start.row);
        let width = fit(target.columns(), columns).min(MAX_COLUMNS - target.start.column);
        let end = Cell::new(
            target.start.row + height - 1,
            target.start.column + width - 1,
        );
        let target = Range::new(target.start, end);
        limit(target)?;
        let (mut merged, mut has_merged) = self.merged_around(selection, target)?;
        let mut operations = Vec::new();
        let mut looks = Vec::new();
        for top in (0..height).step_by(rows as usize) {
            for left in (0..width).step_by(columns as usize) {
                for clipped in &clip.cells {
                    let (row, column) = (top + clipped.row, left + clipped.column);
                    // За краем листа ячейке встать некуда.
                    if row >= height || column >= width {
                        continue;
                    }
                    let cell = Cell::new(target.start.row + row, target.start.column + column);
                    let origin = Cell::new(
                        clip.range.start.row + clipped.row,
                        clip.range.start.column + clipped.column,
                    );
                    let content = match &clipped.formula {
                        Some(formula) if clip.is_cut => Content::Formula(Arc::clone(formula)),
                        Some(formula) => Content::Formula(Arc::new(formula.offset(
                            i64::from(cell.row) - i64::from(origin.row),
                            i64::from(cell.column) - i64::from(origin.column),
                        ))),
                        None => Content::Value(clipped.value.clone()),
                    };
                    let key = CellKey::new(sheet, cell);
                    operations.push(Operation::SetCell { key, content });
                    looks.push((cell, clipped.format));
                }
                for known in &clip.merged {
                    let place = |cell: Cell| {
                        Cell::new(
                            target.start.row + top + cell.row,
                            target.start.column + left + cell.column,
                        )
                    };
                    let place = Range::new(place(known.start), place(known.end));
                    if target.contains(place.end) {
                        merged.push(place);
                        has_merged = true;
                    }
                }
            }
        }
        operations.extend(
            self.restyle_cells(sheet, looks.into_iter(), |index, format| {
                *format = clip.formats[*index].clone();
            }),
        );
        if has_merged {
            operations.push(Operation::SetMerged { sheet, merged });
        }
        Ok(SheetsTransaction::new(LABEL, operations).select(Selection {
            sheet,
            active: target.start,
            anchor: target.end,
        }))
    }
}

#[cfg(test)]
mod tests {
    use ro_i18n::Language;

    use super::*;

    #[test]
    fn formulas_follow_the_copy_and_fill_the_selection() {
        let mut book = Workbook::with_sheet("Данные").unwrap();
        let sheet = book.book.sheets()[0].id;
        let key = |row, column| CellKey::new(sheet, Cell::new(row, column));
        let mut session = ro_session::Session::new(book.clone());
        for (place, text) in [(key(0, 0), "2"), (key(1, 0), "3"), (key(0, 1), "=A1*2")] {
            let edit = session
                .model()
                .enter(place, text, Language::English)
                .unwrap();
            session.commit(edit).unwrap();
        }
        let from = Selection::cell(key(0, 1));
        let clip = session.model().clip(&from).unwrap();
        let to = Selection {
            sheet,
            active: Cell::new(1, 1),
            anchor: Cell::new(2, 1),
        };
        let edit = session.model().paste_clip(&clip, &to).unwrap();
        session.commit(edit).unwrap();
        book = session.model().clone();
        assert_eq!(book.book.view(key(1, 1)).value, Value::Number(6.0));
        assert_eq!(book.book.view(key(2, 1)).value, Value::Number(0.0));
        let cut = book.clip(&from).unwrap().cut();
        let edit = book.paste_clip(&cut, &Selection::cell(key(5, 5))).unwrap();
        session.commit(edit).unwrap();
        let value = &session.model().book.view(key(5, 5)).value;
        assert_eq!(*value, Value::Number(4.0));
    }
}
