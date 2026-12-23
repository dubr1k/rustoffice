//! Области ячеек с учётом объединений и замена части таблицы одной операцией.

use std::collections::{BTreeMap, HashMap, HashSet};

use ro_i18n::Phrase;

use super::{Axis, outside, protected};
use crate::{
    Document, EditError, Fragment, Operation, Paragraph, ParagraphId, Place, Position, Selection,
    Table,
};

/// Строка и столбец ячейки с нуля.
pub type CellPlace = (u32, u32);

/// Прямоугольник, который занимает одна ячейка.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CellArea {
    pub row: u32,
    pub column: u32,
    pub rows: u32,
    pub columns: u32,
}

impl CellArea {
    pub fn contains(&self, row: u32, column: u32) -> bool {
        (self.row..self.row + self.rows).contains(&row)
            && (self.column..self.column + self.columns).contains(&column)
    }

    pub fn is_merged(&self) -> bool {
        self.rows > 1 || self.columns > 1
    }

    /// Начало и длина вдоль оси.
    pub(super) fn along(&self, axis: Axis) -> (u32, u32) {
        match axis {
            Axis::Rows => (self.row, self.rows),
            Axis::Columns => (self.column, self.columns),
        }
    }

    pub(super) fn with(mut self, axis: Axis, (start, size): (u32, u32)) -> Self {
        match axis {
            Axis::Rows => (self.row, self.rows) = (start, size),
            Axis::Columns => (self.column, self.columns) = (start, size),
        }
        self
    }

    pub(super) fn join(&self, other: &Self) -> Self {
        let (row, column) = (self.row.min(other.row), self.column.min(other.column));
        let bottom = (self.row + self.rows).max(other.row + other.rows);
        let right = (self.column + self.columns).max(other.column + other.columns);
        Self {
            row,
            column,
            rows: bottom - row,
            columns: right - column,
        }
    }

    /// Граница проходит через другую область.
    pub(super) fn cuts(&self, other: &Self) -> bool {
        let is_apart = other.row >= self.row + self.rows
            || self.row >= other.row + other.rows
            || other.column >= self.column + self.columns
            || self.column >= other.column + other.columns;
        !is_apart && self.join(other) != *self
    }
}

/// Замена соседних абзацев таблицы вместе с её сеткой.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct CellsContent {
    pub index: usize,
    /// Место первого заменяемого абзаца в документе и их число.
    pub at: usize,
    pub count: usize,
    pub table: Table,
    pub paragraphs: Vec<Paragraph>,
}

pub(super) fn cell_of(paragraph: &Paragraph) -> Option<(usize, u32, u32)> {
    match paragraph.place {
        Place::Cell { table, row, column } => Some((table as usize, row, column)),
        Place::Body => None,
    }
}

impl Table {
    /// Ячейка, которой принадлежит место сетки.
    pub fn area_at(&self, row: u32, column: u32) -> CellArea {
        self.merged_areas()
            .find(|area| area.contains(row, column))
            .unwrap_or(CellArea {
                row,
                column,
                rows: 1,
                columns: 1,
            })
    }

    pub(super) fn merged_areas(&self) -> impl Iterator<Item = CellArea> {
        let spans = self.spans.iter();
        spans.map(|((row, column), (rows, columns))| CellArea {
            row: *row,
            column: *column,
            rows: *rows,
            columns: *columns,
        })
    }

    /// Ячейки каждой строки слева направо. Вертикальное объединение
    /// повторяется во всех своих строках.
    pub fn layout(&self) -> Vec<Vec<CellArea>> {
        let mut open: BTreeMap<u32, CellArea> = BTreeMap::new();
        let mut output = Vec::with_capacity(self.rows as usize);
        for row in 0..self.rows {
            open.retain(|_, area| row < area.row + area.rows);
            let mut cells = Vec::new();
            let mut column = 0;
            while column < self.columns {
                let area = open.get(&column).copied().unwrap_or_else(|| {
                    let span = self.spans.get(&(row, column)).copied();
                    let (rows, columns) = span.unwrap_or((1, 1));
                    CellArea {
                        row,
                        column,
                        rows: rows.max(1),
                        columns: columns.max(1),
                    }
                });
                if area.rows > 1 {
                    open.insert(column, area);
                }
                column += area.columns;
                cells.push(area);
            }
            output.push(cells);
        }
        output
    }

    /// Ячейки, через которые проходит строка или столбец.
    pub(super) fn crossed(&self, axis: Axis, line: u32) -> Vec<CellArea> {
        let layout = self.layout();
        match axis {
            Axis::Rows => layout.into_iter().nth(line as usize).unwrap_or_default(),
            Axis::Columns => {
                let rows = layout.into_iter().enumerate();
                rows.flat_map(|(row, cells)| {
                    let own = cells.into_iter();
                    own.filter(move |area| area.row == row as u32 && area.contains(area.row, line))
                })
                .collect()
            }
        }
    }

    /// Запоминает размер ячейки. Одиночные в перечне не хранятся.
    pub(super) fn set_area(&mut self, area: CellArea) {
        let place = (area.row, area.column);
        if area.is_merged() {
            self.spans.insert(place, (area.rows, area.columns));
        } else {
            self.spans.remove(&place);
        }
    }
}

impl Document {
    /// Таблица и ячейки, в которых стоят концы выделения.
    pub fn selected_cells(&self, selection: &Selection) -> Option<(usize, CellPlace, CellPlace)> {
        let place = |position: Position| cell_of(self.paragraph(position.paragraph).ok()?);
        let (table, row, column) = place(selection.anchor)?;
        let (other, last_row, last_column) = place(selection.head)?;
        (table == other).then_some((table, (row, column), (last_row, last_column)))
    }

    /// Места абзацев таблицы в документе. Они всегда стоят подряд.
    pub(super) fn table_range(&self, number: usize) -> std::ops::Range<usize> {
        let is_own = |p: &Paragraph| cell_of(p).is_some_and(|(table, ..)| table == number);
        let start = self.paragraphs.iter().position(is_own);
        let start = start.unwrap_or(self.paragraphs.len());
        let count = self.paragraphs[start..].iter().take_while(|p| is_own(p));
        start..start + count.count()
    }

    /// Пустой абзац новой ячейки со свойствами образца. Список не
    /// продолжается: иначе пустые ячейки получили бы номера.
    pub(super) fn blank_cell(
        &self,
        pattern: &Paragraph,
        added: usize,
        (table, row, column): (usize, u32, u32),
    ) -> Paragraph {
        Paragraph {
            id: ParagraphId(self.next_id + added as u32),
            place: Place::Cell {
                table: table as u32,
                row,
                column,
            },
            content: Fragment::default(),
            list: None,
            origin: None,
            template: pattern.origin.or(pattern.template),
            section: None,
            mark: None,
            ..pattern.clone()
        }
    }

    /// Операция, после которой таблица получает новую сетку и абзацы. Абзацы
    /// встают в порядок чтения ячеек, внутри ячейки их порядок сохраняется.
    pub(super) fn arranged(
        &self,
        index: usize,
        table: Table,
        mut paragraphs: Vec<Paragraph>,
    ) -> Result<Operation, EditError> {
        paragraphs.sort_by_key(cell_of);
        if !table.ranges.is_empty() {
            let places = paragraphs.iter().enumerate();
            let places: HashMap<_, _> = places.map(|(at, p)| (p.id, at)).collect();
            let is_reversed = table.ranges.iter().any(|(first, last)| {
                matches!((places.get(first), places.get(last)), (Some(a), Some(b)) if a > b)
            });
            if is_reversed {
                return Err(EditError::Structure(Phrase::new(
                    "Закладка или примечание охватывает несколько ячеек, и правка поменяла бы местами начало и конец",
                    "A bookmark or comment spans several cells and this edit would put its end before its start",
                )));
            }
        }
        let range = self.table_range(index);
        let old = &self.paragraphs[range.clone()];
        let head = old
            .iter()
            .zip(&paragraphs)
            .take_while(|(a, b)| a == b)
            .count();
        let tail = old[head..]
            .iter()
            .rev()
            .zip(paragraphs[head..].iter().rev())
            .take_while(|(a, b)| a == b)
            .count();
        paragraphs.truncate(paragraphs.len() - tail);
        paragraphs.drain(..head);
        Ok(Operation::Cells(Box::new(CellsContent {
            index,
            at: range.start + head,
            count: old.len() - head - tail,
            table,
            paragraphs,
        })))
    }

    pub(crate) fn swap_cells(&mut self, content: &CellsContent) -> Result<Operation, EditError> {
        let CellsContent {
            index,
            at,
            count,
            table,
            paragraphs,
        } = content;
        let own = self.table_range(*index);
        let end = at.checked_add(*count).ok_or_else(outside)?;
        if *at < own.start || end > own.end || !table.is_regular() {
            return Err(outside());
        }
        if self.regular_table(*index)?.origin != table.origin {
            return Err(protected());
        }
        let ids: HashSet<_> = paragraphs.iter().map(|p| p.id).collect();
        let is_own = |p: &Paragraph| {
            cell_of(p).is_some_and(|(number, row, column)| {
                number == *index && row < table.rows && column < table.columns
            })
        };
        let mut rest = self.paragraphs[..*at].iter().chain(&self.paragraphs[end..]);
        let is_known = rest.any(|p| ids.contains(&p.id));
        if ids.len() != paragraphs.len() || is_known || !paragraphs.iter().all(is_own) {
            return Err(outside());
        }
        if paragraphs.is_empty() && *count == own.len() {
            return Err(outside());
        }
        for paragraph in &self.paragraphs[*at..end] {
            if !ids.contains(&paragraph.id) {
                crate::operation::check_content(paragraph)?;
            }
        }
        paragraphs.iter().for_each(|own| self.meet(own.id));
        let old = self
            .paragraphs
            .splice(*at..end, paragraphs.iter().cloned())
            .collect();
        Ok(Operation::Cells(Box::new(CellsContent {
            index: *index,
            at: *at,
            count: paragraphs.len(),
            table: std::mem::replace(&mut self.tables[*index], table.clone()),
            paragraphs: old,
        })))
    }
}
