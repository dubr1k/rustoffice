//! Книга.

use ro_calc::syntax::StructureEdit;
use ro_i18n::Phrase;
use ro_properties::{Properties, Property};
use ro_session::Transaction;
use ro_sheets::{EditError, Operation, SheetLine, Workbook};

use crate::{CLEANING, Count, Inspected, Trace, count};

/// Скрытые строки или столбцы, до которых доходят данные. Остальные ничего не
/// прячут. Соседние собраны вместе: первый номер и сколько их.
fn hidden(book: &Workbook, sheet: ro_calc::SheetId, line: SheetLine) -> Vec<(u32, u32)> {
    let Some(data) = book.book.sheet(sheet).filter(|data| !data.is_empty()) else {
        return Vec::new();
    };
    let last = match line {
        SheetLine::Rows => data.extent().row,
        SheetLine::Columns => data.extent().column,
    };
    let mut output: Vec<(u32, u32)> = Vec::new();
    for at in book.hidden_lines(sheet, line).range(..=last) {
        match output.last_mut() {
            Some((start, length)) if *start + *length == *at => *length += 1,
            _ => output.push((*at, 1)),
        }
    }
    output
}

const LINES: [SheetLine; 2] = [SheetLine::Rows, SheetLine::Columns];

impl Inspected for Workbook {
    fn statistics(&self) -> Vec<Count> {
        let sheets = self.book.sheets();
        let cells = sheets.iter().map(|sheet| sheet.cell_count()).sum();
        let formulas = sheets.iter().map(|sheet| sheet.formulas().count()).sum();
        let tables = self.book.tables().len();
        vec![
            count("sheets", Phrase::new("Листы", "Sheets"), sheets.len()),
            count(
                "cells",
                Phrase::new("Заполненные ячейки", "Filled cells"),
                cells,
            ),
            count("formulas", Phrase::new("Формулы", "Formulas"), formulas),
            count("tables", Phrase::new("Таблицы", "Tables"), tables),
            count(
                "charts",
                Phrase::new("Диаграммы", "Charts"),
                self.charts().count(),
            ),
        ]
    }

    fn traces(&self, trace: Trace) -> usize {
        match trace {
            Trace::Comments => self.threads().count(),
            Trace::HiddenSheets => self.hidden_sheets().count(),
            Trace::HiddenLines => {
                let sheets = self.layouts.iter().map(|layout| layout.id);
                let groups = sheets.flat_map(|sheet| {
                    LINES
                        .into_iter()
                        .flat_map(move |line| hidden(self, sheet, line))
                });
                groups.map(|(_, length)| length as usize).sum()
            }
            Trace::Properties => self.properties.len(),
            _ => 0,
        }
    }

    fn removal(&self, trace: Trace) -> Result<Transaction<Self>, EditError> {
        let mut operations = Vec::new();
        match trace {
            Trace::Comments => {
                let busy = self.layouts.iter().filter(|one| !one.comments.is_empty());
                operations.extend(busy.map(|layout| Operation::SetComments {
                    sheet: layout.id,
                    comments: Vec::new(),
                }));
            }
            Trace::HiddenSheets => {
                for sheet in self.hidden_sheets() {
                    operations.extend(self.remove_sheet(sheet)?.operations);
                }
            }
            Trace::HiddenLines => {
                for sheet in self.layouts.iter().map(|layout| layout.id) {
                    for line in LINES {
                        // С конца: номера остальных при этом не меняются.
                        for (at, count) in hidden(self, sheet, line).into_iter().rev() {
                            let edit = match line {
                                SheetLine::Rows => StructureEdit::DeleteRows { at, count },
                                SheetLine::Columns => StructureEdit::DeleteColumns { at, count },
                            };
                            operations.extend(self.edit_structure(sheet, edit)?.operations);
                        }
                    }
                }
            }
            Trace::Properties => return Ok(self.describe(Properties::default())),
            _ => {}
        }
        Ok(Transaction::new(CLEANING, operations))
    }

    fn editable(&self) -> &'static [Property] {
        Property::OFFICE
    }

    fn properties(&self) -> Option<&Properties> {
        Some(&self.properties)
    }

    fn set_properties(&self, properties: Properties) -> Vec<Operation> {
        vec![Operation::SetProperties(Box::new(properties))]
    }
}
