//! Строки и столбцы в таблице с объединёнными ячейками.
//!
//! Объединение, через которое проходит новая строка, растёт. При удалении его
//! части оно сжимается, а содержимое остаётся.

use std::collections::HashMap;

use super::cells::{CellArea, cell_of};
use super::{Axis, TableLine, protected};
use crate::{Document, EditError, Operation, Paragraph, Place, Table};

fn put(paragraph: &mut Paragraph, area: CellArea) {
    if let Place::Cell { row, column, .. } = &mut paragraph.place {
        (*row, *column) = (area.row, area.column);
    }
}

impl Document {
    /// Абзацы и сетка таблицы после переноса каждой ячейки. `None` удаляет её.
    fn moved_cells(
        &self,
        number: usize,
        table: &mut Table,
        change: impl Fn(CellArea) -> Option<CellArea>,
    ) -> Vec<Paragraph> {
        let old = &self.tables[number];
        table.spans.clear();
        for area in old.merged_areas().filter_map(&change) {
            table.set_area(area);
        }
        let single = |row, column| {
            let (rows, columns) = old.spans.get(&(row, column)).copied().unwrap_or((1, 1));
            CellArea {
                row,
                column,
                rows,
                columns,
            }
        };
        table.edges.vertical.clear();
        for (&row, line) in &old.edges.vertical {
            for (&column, &align) in line {
                if let Some(area) = change(single(row, column)) {
                    table
                        .edges
                        .vertical
                        .entry(area.row)
                        .or_default()
                        .insert(area.column, align);
                }
            }
        }
        let own = self.paragraphs()[self.table_range(number)].iter();
        own.filter_map(|paragraph| {
            let (_, row, column) = cell_of(paragraph)?;
            let mut paragraph = paragraph.clone();
            put(&mut paragraph, change(single(row, column))?);
            Some(paragraph)
        })
        .collect()
    }

    pub(super) fn insert_merged(
        &self,
        number: usize,
        axis: Axis,
        at: u32,
        count: u32,
        share: u32,
    ) -> Result<Operation, EditError> {
        let old = &self.tables[number];
        let near = at.saturating_sub(1);
        let mut table = old.clone();
        if axis == Axis::Columns {
            table.widths[near as usize] -= share * count;
            let added = std::iter::repeat_n(share, count as usize);
            table.widths.splice(at as usize..at as usize, added);
        }
        let line = TableLine::added(old.lines(axis), at, near);
        let (total, lines) = table.change(axis);
        *total += count;
        let added = std::iter::repeat_n(line, count as usize);
        lines.splice(at as usize..at as usize, added);
        let mut paragraphs = self.moved_cells(number, &mut table, |area| {
            let (start, size) = area.along(axis);
            Some(match (start >= at, start + size > at) {
                (true, _) => area.with(axis, (start + count, size)),
                (false, true) => area.with(axis, (start, size + count)),
                (false, false) => area,
            })
        });
        let mut first: HashMap<_, &Paragraph> = HashMap::new();
        for paragraph in &self.paragraphs()[self.table_range(number)] {
            first.entry(cell_of(paragraph)).or_insert(paragraph);
        }
        let mut added = 0;
        for area in old.crossed(axis, near) {
            let (start, size) = area.along(axis);
            if at > 0 && start + size > at {
                continue;
            }
            let pattern = first.get(&Some((number, area.row, area.column)));
            let pattern = pattern.ok_or_else(protected)?;
            for step in 0..count {
                let cell = area.with(axis, (at + step, 1));
                table.set_area(cell);
                let place = (number, cell.row, cell.column);
                paragraphs.push(self.blank_cell(pattern, added, place));
                added += 1;
            }
        }
        self.arranged(number, table, paragraphs)
    }

    pub(super) fn remove_merged(
        &self,
        number: usize,
        axis: Axis,
        at: u32,
        count: u32,
    ) -> Result<Operation, EditError> {
        let mut table = self.tables[number].clone();
        let end = at + count;
        if axis == Axis::Columns {
            let freed: u32 = table.widths.drain(at as usize..end as usize).sum();
            // Место получает сосед слева, у первого столбца — справа.
            table.widths[at.saturating_sub(1) as usize] += freed;
        }
        let (total, lines) = table.change(axis);
        *total -= count;
        lines.drain(at as usize..end as usize);
        let paragraphs = self.moved_cells(number, &mut table, |area| {
            let (start, size) = area.along(axis);
            let lost = (start + size).min(end).saturating_sub(start.max(at));
            let start = match start {
                start if start < at => start,
                start if start >= end => start - count,
                _ => at,
            };
            (size > lost).then(|| area.with(axis, (start, size - lost)))
        });
        self.arranged(number, table, paragraphs)
    }
}
