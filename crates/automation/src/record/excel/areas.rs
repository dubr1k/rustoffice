//! Ячейки собираются в прямоугольники, чтобы код был коротким.

use std::collections::BTreeSet;

use ro_calc::{Cell, Range};

use super::super::script::literal;
use crate::excel::short;

/// Длиннее адрес `Range` не принимает.
const MAX_ADDRESS: usize = 240;

/// Выражения `Range("A1:B2,D4")`, каждое с адресом допустимой длины.
pub(super) fn ranges(areas: &[Range]) -> Vec<String> {
    let mut output: Vec<String> = Vec::new();
    for area in areas {
        let own = short(*area);
        match output.last_mut() {
            Some(last) if last.len() + own.len() < MAX_ADDRESS => {
                last.push(',');
                last.push_str(&own);
            }
            _ => output.push(own),
        }
    }
    let ranges = output.iter().map(|own| format!("Range({})", literal(own)));
    ranges.collect()
}

/// Прямоугольник вокруг всех ячеек.
pub(super) fn bounds(cells: &BTreeSet<Cell>) -> Option<Range> {
    let first = cells.first()?;
    let mut own = Range::cell(*first);
    for cell in cells {
        own.start.row = own.start.row.min(cell.row);
        own.start.column = own.start.column.min(cell.column);
        own.end.row = own.end.row.max(cell.row);
        own.end.column = own.end.column.max(cell.column);
    }
    Some(own)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::excel::areas;

    #[test]
    fn cells_become_rectangles() {
        let mut cells: BTreeSet<Cell> = Range::new(Cell::new(0, 0), Cell::new(2, 1))
            .cells()
            .collect();
        cells.insert(Cell::new(4, 3));
        let own = areas(&cells);
        assert_eq!(ranges(&own), ["Range(\"A1:B3,D5\")"]);
        assert_eq!(
            bounds(&cells),
            Some(Range::new(Cell::new(0, 0), Cell::new(4, 3)))
        );
    }
}
