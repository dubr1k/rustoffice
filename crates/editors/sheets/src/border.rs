//! Границы ячеек: вид линии и правка сторон диапазона.

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS};
use ro_i18n::Phrase;

use crate::{EditError, Selection, SheetsTransaction, Workbook};

const LABEL: Phrase = Phrase::new("Границы ячеек", "Cell borders");

/// Вид линии. Набор тот же, что в Excel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum BorderLine {
    Hair,
    Dotted,
    Dashed,
    DashDot,
    DashDotDot,
    Thin,
    MediumDashed,
    MediumDashDot,
    MediumDashDotDot,
    SlantDashDot,
    Medium,
    Thick,
    Double,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct CellBorder {
    pub line: BorderLine,
    /// `None` — автоматический цвет.
    pub color: Option<[u8; 3]>,
}

impl CellBorder {
    pub const THIN: Self = Self {
        line: BorderLine::Thin,
        color: None,
    };
}

/// Границы ячейки слева, справа, сверху и снизу.
pub type CellBorders = [Option<CellBorder>; 4];

/// Какие линии диапазона меняются.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum BorderSides {
    All,
    Outline,
    Inside,
    Left,
    Right,
    Top,
    Bottom,
}

/// Номера сторон в [`CellBorders`].
const LEFT: usize = 0;
const RIGHT: usize = 1;
const TOP: usize = 2;
const BOTTOM: usize = 3;

impl BorderSides {
    fn include(self, side: usize, is_outer: bool) -> bool {
        match self {
            Self::All => true,
            Self::Outline => is_outer,
            Self::Inside => !is_outer,
            Self::Left => is_outer && side == LEFT,
            Self::Right => is_outer && side == RIGHT,
            Self::Top => is_outer && side == TOP,
            Self::Bottom => is_outer && side == BOTTOM,
        }
    }
}

/// Сторона, которой касается соседняя ячейка.
fn opposite(side: usize) -> usize {
    [RIGHT, LEFT, BOTTOM, TOP][side]
}

fn neighbour(cell: Cell, side: usize) -> Option<Cell> {
    let Cell { row, column } = cell;
    Some(match side {
        LEFT => Cell::new(row, column.checked_sub(1)?),
        RIGHT => Cell::new(row, Some(column + 1).filter(|next| *next < MAX_COLUMNS)?),
        TOP => Cell::new(row.checked_sub(1)?, column),
        _ => Cell::new(Some(row + 1).filter(|next| *next < MAX_ROWS)?, column),
    })
}

impl Workbook {
    /// Проводит или убирает линии. Общая линия с соседней ячейкой одна,
    /// поэтому прежняя запись соседа на этой стороне убирается.
    pub fn set_borders(
        &self,
        selection: &Selection,
        sides: BorderSides,
        border: Option<CellBorder>,
    ) -> Result<SheetsTransaction, EditError> {
        let range = selection.range();
        crate::commands::limit(range)?;
        let layout = self.layout(selection.sheet);
        let wanted = |cell: Cell| -> [bool; 4] {
            // Внутри объединённой области линий нет.
            let area = layout.and_then(|layout| layout.merged_at(cell));
            let area = area.unwrap_or(ro_calc::Range::cell(cell));
            let edges = [
                (
                    cell.column == area.start.column,
                    cell.column == range.start.column,
                ),
                (
                    cell.column == area.end.column,
                    cell.column == range.end.column,
                ),
                (cell.row == area.start.row, cell.row == range.start.row),
                (cell.row == area.end.row, cell.row == range.end.row),
            ];
            std::array::from_fn(|side| {
                let (is_edge, is_outer) = edges[side];
                is_edge && sides.include(side, is_outer)
            })
        };
        let inside = range.cells().map(|cell| (cell, wanted(cell)));
        let outside = range
            .cells()
            .filter(|cell| {
                cell.row == range.start.row
                    || cell.row == range.end.row
                    || cell.column == range.start.column
                    || cell.column == range.end.column
            })
            .flat_map(|cell| {
                let wanted = wanted(cell);
                (0..4)
                    .filter(move |side| wanted[*side])
                    .filter_map(move |side| Some((neighbour(cell, side)?, opposite(side))))
            })
            .filter(|(cell, side)| {
                let key = ro_calc::CellKey::new(selection.sheet, *cell);
                !range.contains(*cell) && self.format(key).borders[*side].is_some()
            });
        let changes = inside
            .map(|(cell, wanted)| (cell, (wanted, border)))
            .chain(outside.map(|(cell, side)| {
                let mut cleared = [false; 4];
                cleared[side] = true;
                (cell, (cleared, None))
            }));
        let operations = self.restyle_cells(selection.sheet, changes, |(sides, border), format| {
            for (known, wanted) in format.borders.iter_mut().zip(sides) {
                if *wanted {
                    *known = *border;
                }
            }
        });
        Ok(SheetsTransaction::new(LABEL, operations).select(*selection))
    }
}
