//! Объединения ячеек таблицы прямоугольниками.
//!
//! Правка состава таблицы двигает прямоугольники, а пометки ячеек
//! расставляются по ним заново.

use crate::Table;

/// Объединённая область: первая ячейка и размеры.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Area {
    pub row: usize,
    pub column: usize,
    pub rows: usize,
    pub columns: usize,
}

impl Area {
    pub fn single((row, column): (usize, usize)) -> Self {
        Self {
            row,
            column,
            rows: 1,
            columns: 1,
        }
    }

    pub fn contains(&self, (row, column): (usize, usize)) -> bool {
        (self.row..self.row + self.rows).contains(&row)
            && (self.column..self.column + self.columns).contains(&column)
    }

    pub fn cells(self) -> impl Iterator<Item = (usize, usize)> {
        let rows = self.row..self.row + self.rows;
        rows.flat_map(move |row| {
            (self.column..self.column + self.columns).map(move |column| (row, column))
        })
    }

    fn is_apart(&self, other: &Self) -> bool {
        self.row + self.rows <= other.row
            || other.row + other.rows <= self.row
            || self.column + self.columns <= other.column
            || other.column + other.columns <= self.column
    }

    /// Прямоугольник вокруг обеих областей.
    pub fn join(&self, other: &Self) -> Self {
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

    /// Пересекает ли область другую так, что та остаётся снаружи частично.
    pub fn cuts(&self, other: &Self) -> bool {
        !self.is_apart(other) && self.join(other) != *self
    }

    fn is_merge(&self) -> bool {
        self.rows * self.columns > 1
    }
}

/// Объединения таблицы. Повреждённый файл может описать их поверх друг друга
/// или за краем: берётся то, что не противоречит предыдущим.
pub(super) fn areas(table: &Table) -> Vec<Area> {
    let mut output: Vec<Area> = Vec::new();
    let (rows, columns) = (table.rows.len(), table.widths.len());
    for (row, line) in table.rows.iter().enumerate() {
        for (column, cell) in line.cells.iter().enumerate().take(columns) {
            if cell.is_covered {
                continue;
            }
            let own = Area {
                row,
                column,
                rows: (cell.span.1.max(1) as usize).min(rows - row),
                columns: (cell.span.0.max(1) as usize).min(columns - column),
            };
            if own.is_merge() && output.iter().all(|known| known.is_apart(&own)) {
                output.push(own);
            }
        }
    }
    output
}

/// Область, в которую входит ячейка.
pub(super) fn area_at(areas: &[Area], cell: (usize, usize)) -> Area {
    let found = areas.iter().find(|area| area.contains(cell));
    found.copied().unwrap_or(Area::single(cell))
}

/// Расставляет пометки объединений заново.
pub(super) fn cover(table: &mut Table, areas: &[Area]) {
    let columns = table.widths.len();
    for row in &mut table.rows {
        for cell in row.cells.iter_mut().take(columns) {
            cell.is_covered = false;
            cell.span = (1, 1);
        }
    }
    for area in areas.iter().filter(|area| area.is_merge()) {
        for (row, column) in area.cells() {
            let (is_top, is_left) = (row == area.row, column == area.column);
            let cell = &mut table.rows[row].cells[column];
            cell.is_covered = !(is_top && is_left);
            cell.span = (
                if is_left { area.columns as u32 } else { 0 },
                if is_top { area.rows as u32 } else { 0 },
            );
        }
    }
}

/// Сдвигает области после вставки строки или столбца перед `at`.
/// `side` выбирает начало и длину по нужной оси.
pub(super) fn grow(
    areas: &mut [Area],
    at: usize,
    side: impl Fn(&mut Area) -> (&mut usize, &mut usize),
) {
    for area in areas {
        let (start, length) = side(area);
        if *start >= at {
            *start += 1;
        } else if at < *start + *length {
            *length += 1;
        }
    }
}

/// Сдвигает области после удаления строки или столбца `at`.
pub(super) fn shrink(
    areas: &mut Vec<Area>,
    at: usize,
    side: impl Fn(&mut Area) -> (&mut usize, &mut usize),
) {
    areas.retain_mut(|area| {
        let (start, length) = side(area);
        if *start > at {
            *start -= 1;
        } else if at < *start + *length {
            *length -= 1;
        }
        *length > 0
    });
}

pub(super) fn by_rows(area: &mut Area) -> (&mut usize, &mut usize) {
    (&mut area.row, &mut area.rows)
}

pub(super) fn by_columns(area: &mut Area) -> (&mut usize, &mut usize) {
    (&mut area.column, &mut area.columns)
}
