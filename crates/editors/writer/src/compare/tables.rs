//! Таблицы: строки сопоставляются по тексту, ячейки сравниваются как
//! отдельные документы. Добавление и удаление самих строк исправлением не
//! отмечается, отмечен только их текст.

use std::collections::BTreeSet;

use super::blocks::{Block, Pair, align, place_in, table_in, table_rows};
use super::build::Build;
use crate::{
    Axis, Document, EditError, Operation, ParagraphId, Place, Position, RevisionKind, Selection,
};

/// Таблица этого места, которая начинается абзацем. Сам абзац бывает и во
/// вложенной таблице, если с неё начинается первая ячейка.
pub(super) fn table_of(
    document: &Document,
    place: Place,
    id: ParagraphId,
) -> Result<usize, EditError> {
    let own = document.paragraph(id)?.place;
    table_in(document, place, own).ok_or(EditError::InvalidFragment)
}

fn row_of(document: &Document, table: usize, id: ParagraphId) -> Result<u32, EditError> {
    let place = document.paragraph(id)?.place;
    let place = place_in(document, table, place).ok_or(EditError::InvalidFragment)?;
    Ok(place.0)
}

/// Ячейки, в которых есть абзацы.
fn cells(document: &Document, number: usize) -> BTreeSet<(u32, u32)> {
    let places = document.paragraphs().iter().map(|own| own.place);
    places
        .filter_map(|place| match place {
            Place::Cell { table, row, column } if table as usize == number => Some((row, column)),
            _ => None,
        })
        .collect()
}

fn cell(table: usize, row: u32, column: u32) -> Place {
    Place::Cell {
        table: table as u32,
        row,
        column,
    }
}

impl Build<'_> {
    pub(super) fn compare_table(
        &mut self,
        other: &Document,
        (place, own): (Place, ParagraphId),
        (to, theirs): (Place, ParagraphId),
    ) -> Result<(), EditError> {
        let table = table_of(self.work(), place, own)?;
        let revised = table_of(other, to, theirs)?;
        let (a, b) = (&self.work().tables[table], &other.tables[revised]);
        if a.columns == b.columns && a.spans.is_empty() && b.spans.is_empty() {
            return self.compare_rows(other, table, revised);
        }
        if (a.rows, a.columns, &a.spans) != (b.rows, b.columns, &b.spans) {
            self.losses.skipped += 1;
            return Ok(());
        }
        for (row, column) in cells(self.work(), table) {
            self.compare_place(other, cell(table, row, column), cell(revised, row, column))?;
        }
        Ok(())
    }

    fn compare_rows(
        &mut self,
        other: &Document,
        table: usize,
        revised: usize,
    ) -> Result<(), EditError> {
        let columns = self.work().tables[table].columns;
        let (resource, theirs) = self.resources();
        let old = table_rows(self.work(), table, resource);
        let new = table_rows(other, revised, theirs);
        // Перед этой строкой встанет следующая новая.
        let mut next = 0;
        for pair in align(&old, &new) {
            match pair {
                Pair::Same(a, _) => next = row_of(self.work(), table, a.first())? + 1,
                Pair::Changed(a, b) => {
                    let row = row_of(self.work(), table, a.first())?;
                    let to = row_of(other, revised, b.first())?;
                    for column in 0..columns {
                        self.compare_place(
                            other,
                            cell(table, row, column),
                            cell(revised, to, column),
                        )?;
                    }
                    next = row + 1;
                }
                Pair::Removed(a) => {
                    let row = row_of(self.work(), table, a.first())?;
                    self.strike(|document, place| {
                        place_in(document, table, place).is_some_and(|own| own.0 == row)
                    })?;
                    self.losses.rows += 1;
                    next = row + 1;
                }
                Pair::Added(b) => {
                    let to = row_of(other, revised, b.first())?;
                    let added = self.work().insert_table_lines(table, Axis::Rows, next, 1);
                    let Ok(edit) = added else {
                        self.losses.skipped += 1;
                        continue;
                    };
                    for operation in edit.operations {
                        self.run(operation)?;
                    }
                    for column in 0..columns {
                        self.compare_place(
                            other,
                            cell(table, next, column),
                            cell(revised, to, column),
                        )?;
                    }
                    self.losses.rows += 1;
                    next += 1;
                }
            }
        }
        Ok(())
    }

    /// Отмечает удалённым весь текст таблицы.
    pub(super) fn strike_table(&mut self, place: Place, own: ParagraphId) -> Result<(), EditError> {
        let table = table_of(self.work(), place, own)?;
        self.losses.rows += 1;
        self.strike(|document, place| place_in(document, table, place).is_some())
    }

    fn strike(&mut self, picks: impl Fn(&Document, Place) -> bool) -> Result<(), EditError> {
        let work = self.work();
        let paragraphs = work.paragraphs().iter();
        let picked: Vec<_> = paragraphs
            .filter(|own| !own.is_empty() && picks(work, own.place))
            .map(|own| (own.id, own.content.clone()))
            .collect();
        for (paragraph, content) in picked {
            let mark = self.mark(RevisionKind::Deleted);
            self.run(Operation::Replace {
                paragraph,
                range: 0..content.len(),
                with: content.restyle(|format| format.revision = Some(mark.clone())),
            })?;
        }
        Ok(())
    }

    /// Ставит над пустым абзацем таблицу другого документа.
    pub(super) fn add_table(
        &mut self,
        other: &Document,
        (place, near): (Place, ParagraphId),
        (to, theirs): (Place, ParagraphId),
    ) -> Result<(), EditError> {
        let revised = table_of(other, to, theirs)?;
        let (rows, columns) = (other.tables[revised].rows, other.tables[revised].columns);
        let before = self.work().next_id;
        let caret = Selection::caret(Position::new(near, 0));
        let Ok(edit) = self.work().insert_table(&caret, rows, columns, &[]) else {
            self.losses.skipped += 1;
            return Ok(());
        };
        for operation in edit.operations {
            self.run(operation)?;
        }
        self.losses.rows += 1;
        let table = table_of(self.work(), place, ParagraphId(before))?;
        for (row, column) in cells(other, revised) {
            self.compare_place(other, cell(table, row, column), cell(revised, row, column))?;
        }
        Ok(())
    }
}

/// Первый абзац таблицы, если блок — таблица.
pub(super) fn table_block(block: Block) -> Option<ParagraphId> {
    match block {
        Block::Table(id) => Some(id),
        _ => None,
    }
}
