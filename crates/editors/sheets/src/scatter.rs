//! Что привязано к ячейкам, при сортировке переезжает вместе со строками.

use ro_calc::{Cell, Range};

/// На какое место встала каждая из прежних строк.
pub fn places(order: &[u32]) -> Vec<u32> {
    let mut places = vec![0; order.len()];
    for (to, from) in order.iter().enumerate() {
        places[*from as usize] = to as u32;
    }
    places
}

/// Части области `piece` после перестановки строк области `area`. Соседние
/// строки остаются вместе.
pub fn scatter(piece: Range, area: Range, places: &[u32]) -> Vec<Range> {
    let Some(inside) = piece.intersection(&area) else {
        return vec![piece];
    };
    let first = area.start.row;
    let mut rows: Vec<u32> = (inside.start.row..=inside.end.row)
        .map(|row| first + places[(row - first) as usize])
        .collect();
    rows.sort_unstable();
    let runs = rows.chunk_by(|a, b| a + 1 == *b);
    let mut output: Vec<Range> = runs
        .map(|run| Range {
            start: Cell::new(run[0], inside.start.column),
            end: Cell::new(run[run.len() - 1], inside.end.column),
        })
        .collect();
    if output == [inside] {
        return vec![piece];
    }
    let mut rest = |start: Cell, end: Cell| {
        if start.row <= end.row && start.column <= end.column {
            output.push(Range { start, end });
        }
    };
    if let Some(above) = inside.start.row.checked_sub(1) {
        rest(piece.start, Cell::new(above, piece.end.column));
    }
    rest(Cell::new(inside.end.row + 1, piece.start.column), piece.end);
    if let Some(left) = inside.start.column.checked_sub(1) {
        let start = Cell::new(inside.start.row, piece.start.column);
        rest(start, Cell::new(inside.end.row, left));
    }
    let start = Cell::new(inside.start.row, inside.end.column + 1);
    rest(start, Cell::new(inside.end.row, piece.end.column));
    output
}
