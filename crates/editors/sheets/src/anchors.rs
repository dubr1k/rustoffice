//! Место объектов и закреплённой области после вставки и удаления строк и
//! столбцов.

use ro_calc::syntax::StructureEdit;
use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS};
use ro_i18n::Phrase;

use crate::{ChartAnchor, ChartObject, Corner, EditError, Placement};

/// Английских метрических единиц в пункте: точнее файл место не хранит.
const EMU: f64 = 12_700.0;
/// Пределы стороны объекта в пунктах.
pub(crate) const SMALLEST: f64 = 1.0;
const LIMIT: f64 = 100_000.0;

const PLACE: Phrase = Phrase::new(
    "объект не помещается на листе, либо размер недопустим",
    "the object does not fit on the sheet or its size is not allowed",
);

/// Число закреплённых строк или столбцов после правки.
pub fn move_split(frozen: u32, edit: StructureEdit) -> u32 {
    let last = frozen.checked_sub(1);
    let moved = last.and_then(|last| edit.bounds(0, last));
    moved.map_or(0, |(_, last)| last + 1)
}

/// Углы объекта после правки. У объекта с известным размером второго угла нет.
pub fn move_corners(
    placement: Placement,
    from: Corner,
    to: Option<Corner>,
    edit: StructureEdit,
) -> (Corner, Option<Corner>) {
    match placement {
        Placement::Fixed => (from, to),
        Placement::Move => {
            let start = move_corner(from, edit);
            (start, to.map(|to| follow(to, from, start)))
        }
        Placement::MoveAndSize => (move_corner(from, edit), to.map(|to| move_corner(to, edit))),
    }
}

/// Угол удалённой ячейки встаёт на её границу.
fn move_corner(corner: Corner, edit: StructureEdit) -> Corner {
    if let Some(cell) = edit.cell(corner.cell) {
        return Corner { cell, ..corner };
    }
    let (at, _) = edit.span();
    if edit.is_rows() {
        Corner {
            cell: Cell::new(at, corner.cell.column),
            y: 0.0,
            ..corner
        }
    } else {
        Corner {
            cell: Cell::new(corner.cell.row, at),
            x: 0.0,
            ..corner
        }
    }
}

/// Дальний угол объекта, который только переезжает: размер прежний.
fn follow(to: Corner, from: Corner, start: Corner) -> Corner {
    let shift = |index: u32, old: u32, new: u32| index.saturating_add(new).saturating_sub(old);
    let cell = Cell::new(
        shift(to.cell.row, from.cell.row, start.cell.row),
        shift(to.cell.column, from.cell.column, start.cell.column),
    );
    Corner { cell, ..to }
}

pub(crate) fn move_chart(chart: &mut ChartObject, edit: StructureEdit) {
    move_anchor(&mut chart.anchor, chart.placement, edit);
}

pub(crate) fn move_anchor(anchor: &mut ChartAnchor, placement: Placement, edit: StructureEdit) {
    match anchor {
        ChartAnchor::Sized { from, .. } => {
            *from = move_corners(placement, *from, None, edit).0;
        }
        ChartAnchor::Cells { from, to } => {
            let (start, end) = move_corners(placement, *from, Some(*to), edit);
            *from = start;
            *to = end.unwrap_or(*to);
        }
    }
}

impl ChartAnchor {
    /// Место с точностью файла XLSX. Другие форматы хранят доли мельче, и
    /// сверка после записи увидела бы разницу.
    pub fn settled(self) -> Self {
        let corner = |own: Corner| Corner {
            x: fine(own.x),
            y: fine(own.y),
            ..own
        };
        match self {
            Self::Cells { from, to } => Self::Cells {
                from: corner(from),
                to: corner(to),
            },
            Self::Sized {
                from,
                width,
                height,
            } => Self::Sized {
                from: corner(from),
                width: fine(width),
                height: fine(height),
            },
        }
    }
}

fn fine(points: f64) -> f64 {
    (points * EMU).round() / EMU
}

/// Место в пределах листа, с точностью файла.
pub(crate) fn check_anchor(anchor: ChartAnchor) -> Result<ChartAnchor, EditError> {
    let corner = |corner: Corner| {
        let fits = corner.cell.row < MAX_ROWS && corner.cell.column < MAX_COLUMNS;
        let is_offset = |value: f64| (0.0..=LIMIT).contains(&value);
        let is_good = fits && is_offset(corner.x) && is_offset(corner.y);
        is_good.then(|| Corner {
            x: fine(corner.x),
            y: fine(corner.y),
            ..corner
        })
    };
    let checked = match anchor {
        ChartAnchor::Cells { from, to } => corner(from).zip(corner(to)).and_then(|(from, to)| {
            let is_ahead = to.cell.row >= from.cell.row && to.cell.column >= from.cell.column;
            is_ahead.then_some(ChartAnchor::Cells { from, to })
        }),
        ChartAnchor::Sized {
            from,
            width,
            height,
        } => corner(from).and_then(|from| {
            let is_size = |value: f64| (SMALLEST..=LIMIT).contains(&value);
            (is_size(width) && is_size(height)).then(|| ChartAnchor::Sized {
                from,
                width: fine(width),
                height: fine(height),
            })
        }),
    };
    checked.ok_or(EditError::Rule(PLACE))
}

/// Переносит угол к ячейке. Объект, растянутый по ячейкам, занимает столько же
/// строк и столбцов.
pub(crate) fn moved(anchor: ChartAnchor, cell: Cell) -> ChartAnchor {
    match anchor {
        ChartAnchor::Cells { from, to } => {
            let shift = |far: u32, near: u32, cell: u32| (far - near.min(far)).saturating_add(cell);
            let far = Cell::new(
                shift(to.cell.row, from.cell.row, cell.row),
                shift(to.cell.column, from.cell.column, cell.column),
            );
            ChartAnchor::Cells {
                from: Corner { cell, ..from },
                to: Corner { cell: far, ..to },
            }
        }
        ChartAnchor::Sized { width, height, .. } => ChartAnchor::Sized {
            from: Corner {
                cell,
                ..Corner::default()
            },
            width,
            height,
        },
    }
}

/// Размер в пунктах. Второго угла у объекта больше нет.
pub(crate) fn resized(anchor: ChartAnchor, width: f64, height: f64) -> ChartAnchor {
    let (ChartAnchor::Cells { from, .. } | ChartAnchor::Sized { from, .. }) = anchor;
    ChartAnchor::Sized {
        from,
        width,
        height,
    }
}
