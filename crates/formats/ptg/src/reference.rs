//! Адреса ячеек внутри токенов.

use ro_calc::Cell;
use ro_calc::syntax::{Axis, Corner, RangeRef, SheetSpec};
use ro_codecs::bytes::{Bytes, Put};

use crate::Layout;

const COLUMN: u16 = 0x3FFF;
const RELATIVE_COLUMN: u16 = 0x4000;
const RELATIVE_ROW: u16 = 0x8000;

/// Как записан адрес: сам или смещением от ячейки с формулой.
#[derive(Debug, Clone, Copy)]
pub struct Frame {
    pub layout: Layout,
    /// Ячейка, от которой отсчитываются относительные части.
    pub origin: Option<Cell>,
}

/// Координата и признак относительной.
type Part = (u32, bool);

impl Frame {
    fn row(self, input: &mut Bytes) -> Option<u32> {
        match self.layout {
            Layout::Biff8 => input.u16().map(u32::from),
            Layout::Biff12 => input.u32(),
        }
    }

    fn put_row(self, row: u32, output: &mut Vec<u8>) {
        match self.layout {
            Layout::Biff8 => output.put_u16(row as u16),
            Layout::Biff12 => output.put_u32(row),
        }
    }

    /// Настоящий номер строки или столбца.
    fn place(value: u32, relative: bool, base: Option<u32>, limit: u32) -> Option<Part> {
        let index = match base {
            // Отрицательное смещение записано дополнением, поэтому хватает
            // остатка от деления на размер листа.
            Some(base) if relative => base.wrapping_add(value) & (limit - 1),
            _ => value,
        };
        (index < limit).then_some((index, relative))
    }

    fn parts(self, row: u32, column: u16) -> Option<(Part, Part)> {
        let (rows, columns) = (self.layout.rows(), self.layout.columns());
        let base = self.origin;
        let row = Self::place(
            row,
            column & RELATIVE_ROW != 0,
            base.map(|cell| cell.row),
            rows,
        )?;
        let column = Self::place(
            u32::from(column & COLUMN),
            column & RELATIVE_COLUMN != 0,
            base.map(|cell| cell.column),
            columns,
        )?;
        Some((row, column))
    }

    pub fn cell(self, input: &mut Bytes, sheets: Option<SheetSpec>) -> Option<RangeRef> {
        let row = self.row(input)?;
        let (row, column) = self.parts(row, input.u16()?)?;
        Some(RangeRef {
            sheets,
            start: corner(Some(row), Some(column)),
            end: None,
        })
    }

    pub fn area(self, input: &mut Bytes, sheets: Option<SheetSpec>) -> Option<RangeRef> {
        let rows = (self.row(input)?, self.row(input)?);
        let columns = (input.u16()?, input.u16()?);
        let first = self.parts(rows.0, columns.0)?;
        let last = self.parts(rows.1, columns.1)?;
        let is_whole = |first: Part, last: Part, limit: u32| first.0 == 0 && last.0 == limit - 1;
        // Целые столбцы записаны строками от первой до последней.
        let has_rows = !is_whole(first.0, last.0, self.layout.rows());
        let has_columns = !has_rows || !is_whole(first.1, last.1, self.layout.columns());
        let pick = |parts: (Part, Part)| {
            corner(has_rows.then_some(parts.0), has_columns.then_some(parts.1))
        };
        Some(RangeRef {
            sheets,
            start: pick(first),
            end: Some(pick(last)),
        })
    }

    fn put_parts(self, row: Part, column: Part) -> Option<(u32, u16)> {
        let (rows, columns) = (self.layout.rows(), self.layout.columns());
        if row.0 >= rows || column.0 >= columns {
            return None;
        }
        let shift = |part: Part, base: Option<u32>, limit: u32| match base {
            Some(base) if part.1 => part.0.wrapping_sub(base) & (limit - 1),
            _ => part.0,
        };
        let base = self.origin;
        let mut flags = shift(column, base.map(|cell| cell.column), columns) as u16;
        if row.1 {
            flags |= RELATIVE_ROW;
        }
        if column.1 {
            flags |= RELATIVE_COLUMN;
        }
        Some((shift(row, base.map(|cell| cell.row), rows), flags))
    }

    pub fn put_cell(self, corner: Corner, output: &mut Vec<u8>) -> Option<()> {
        let (row, column) = self.put_parts(part(corner.row?), part(corner.column?))?;
        self.put_row(row, output);
        output.put_u16(column);
        Some(())
    }

    pub fn put_area(self, start: Corner, end: Corner, output: &mut Vec<u8>) -> Option<()> {
        let rows = span(start.row, end.row, self.layout.rows())?;
        let columns = span(start.column, end.column, self.layout.columns())?;
        let first = self.put_parts(rows.0, columns.0)?;
        let last = self.put_parts(rows.1, columns.1)?;
        self.put_row(first.0, output);
        self.put_row(last.0, output);
        output.put_u16(first.1);
        output.put_u16(last.1);
        Some(())
    }
}

fn corner(row: Option<Part>, column: Option<Part>) -> Corner {
    let axis = |part: Part| Axis {
        index: part.0,
        absolute: !part.1,
    };
    Corner {
        row: row.map(axis),
        column: column.map(axis),
    }
}

fn part(axis: Axis) -> Part {
    (axis.index, !axis.absolute)
}

/// Границы по возрастанию. Без координаты — от края до края листа.
fn span(start: Option<Axis>, end: Option<Axis>, limit: u32) -> Option<(Part, Part)> {
    match (start, end) {
        (None, None) => Some(((0, false), (limit - 1, false))),
        (Some(start), Some(end)) if start.index <= end.index => Some((part(start), part(end))),
        (Some(start), Some(end)) => Some((part(end), part(start))),
        _ => None,
    }
}
