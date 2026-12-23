//! Куда переместились адреса одного листа.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, Range, SheetId};
use ro_sheets::{Corner, Placement, StructureChange, move_corners, move_split, places, scatter};

enum Step {
    Edit(StructureEdit),
    /// Перестановка строк области. Она двигает то, что привязано к самим
    /// ячейкам: примечания и гиперссылки. Остальное остаётся на листе.
    Sort(Range, Vec<u32>),
}

/// Правки строк и столбцов одного листа по порядку.
pub(super) struct Track {
    steps: Vec<Step>,
}

impl Track {
    pub fn new(changes: &[StructureChange], sheet: SheetId) -> Self {
        let steps = changes.iter().filter_map(|change| match change {
            StructureChange::Cells {
                sheet: id, edit, ..
            } if *id == sheet => Some(Step::Edit(*edit)),
            StructureChange::Sort {
                sheet: id,
                range,
                order,
            } if *id == sheet => Some(Step::Sort(*range, places(order))),
            _ => None,
        });
        Self {
            steps: steps.collect(),
        }
    }

    pub fn is_still(&self) -> bool {
        self.steps.is_empty()
    }

    fn edits(&self) -> impl Iterator<Item = &StructureEdit> {
        self.steps.iter().filter_map(|step| match step {
            Step::Edit(edit) => Some(edit),
            Step::Sort(..) => None,
        })
    }

    fn lines(&self, rows: bool) -> impl Iterator<Item = &StructureEdit> {
        self.edits().filter(move |edit| edit.is_rows() == rows)
    }

    pub fn moves_columns(&self) -> bool {
        self.lines(false).next().is_some()
    }

    pub fn row(&self, row: u32) -> Option<u32> {
        self.lines(true).try_fold(row, |row, edit| edit.index(row))
    }

    pub fn column(&self, column: u32) -> Option<u32> {
        self.lines(false)
            .try_fold(column, |column, edit| edit.index(column))
    }

    /// Новое место ячейки вместе с её примечанием.
    pub fn cell(&self, cell: Cell) -> Option<Cell> {
        self.steps.iter().try_fold(cell, |cell, step| match step {
            Step::Edit(edit) => edit.cell(cell),
            Step::Sort(range, places) => Some(match range.contains(cell) {
                true => {
                    let row = places[(cell.row - range.start.row) as usize];
                    Cell::new(range.start.row + row, cell.column)
                }
                false => cell,
            }),
        })
    }

    pub fn range(&self, range: Range) -> Option<Range> {
        self.edits()
            .try_fold(range, |range, edit| edit.range(range))
    }

    /// Куда попали ячейки области. Сортировка может разделить её на части.
    pub fn pieces(&self, range: Range) -> Vec<Range> {
        self.steps
            .iter()
            .fold(vec![range], |pieces, step| match step {
                Step::Edit(edit) => {
                    let pieces = pieces.into_iter();
                    pieces.filter_map(|piece| edit.range(piece)).collect()
                }
                Step::Sort(area, places) => {
                    let pieces = pieces.into_iter();
                    pieces
                        .flat_map(|piece| scatter(piece, *area, places))
                        .collect()
                }
            })
    }

    /// Число закреплённых строк или столбцов.
    pub fn split(&self, frozen: u32, rows: bool) -> u32 {
        self.lines(rows)
            .fold(frozen, |frozen, edit| move_split(frozen, *edit))
    }

    /// Углы объекта поверх листа.
    pub fn corners(
        &self,
        placement: Placement,
        from: Corner,
        to: Option<Corner>,
    ) -> (Corner, Option<Corner>) {
        self.edits().fold((from, to), |(from, to), edit| {
            move_corners(placement, from, to, *edit)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_sorted_range_falls_apart() {
        let range = |text: &str| Range::parse(text).unwrap();
        let track = Track {
            steps: vec![Step::Sort(range("A2:B5"), vec![3, 0, 1, 2])],
        };
        let pieces = |text: &str| -> Vec<String> {
            let pieces = track.pieces(range(text));
            pieces.iter().map(Range::to_string).collect()
        };
        assert_eq!(pieces("A2"), ["A5"]);
        assert_eq!(pieces("A2:A3"), ["A2", "A5"]);
        assert_eq!(pieces("A3:B4"), ["A2:B3"]);
        assert_eq!(pieces("A2:A5"), ["A2:A5"]);
        assert_eq!(pieces("A1:C2"), ["A5:B5", "A1:C1", "C2"]);
        assert_eq!(track.cell(Cell::new(1, 0)), Some(Cell::new(4, 0)));
    }
}
