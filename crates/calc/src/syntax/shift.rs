use super::ast::{Axis, Corner, Expr, RangeRef, SheetSpec};
use crate::address::{Cell, MAX_COLUMNS, MAX_ROWS, Range};

/// Сдвигает относительные ссылки, как при копировании формулы.
/// Ссылка, вышедшая за лист, становится #REF!.
pub fn offset_references(expr: Expr, rows: i64, columns: i64) -> Expr {
    if rows == 0 && columns == 0 {
        return expr;
    }
    expr.transform(&mut |node| match node {
        Expr::Reference(reference) => {
            let corner = |corner: Corner| {
                Some(Corner {
                    row: shift(corner.row, rows, MAX_ROWS)?,
                    column: shift(corner.column, columns, MAX_COLUMNS)?,
                })
            };
            let start = corner(reference.start);
            let end = match reference.end {
                Some(end) => corner(end).map(Some),
                None => Some(None),
            };
            match (start, end) {
                (Some(start), Some(end)) => Expr::Reference(RangeRef {
                    start,
                    end,
                    ..reference
                }),
                _ => Expr::BrokenReference(reference.sheets),
            }
        }
        other => other,
    })
}

/// То же для формул правил листа и имён: ссылка за краем продолжается с
/// противоположного края, как в Excel.
pub fn wrap_references(expr: Expr, rows: i64, columns: i64) -> Expr {
    if rows == 0 && columns == 0 {
        return expr;
    }
    let axis = |axis: Option<Axis>, by: i64, limit: u32| {
        axis.map(|axis| Axis {
            index: match axis.absolute {
                true => axis.index,
                false => (i64::from(axis.index) + by).rem_euclid(i64::from(limit)) as u32,
            },
            ..axis
        })
    };
    let corner = |corner: Corner| Corner {
        row: axis(corner.row, rows, MAX_ROWS),
        column: axis(corner.column, columns, MAX_COLUMNS),
    };
    // Область во весь лист остаётся целой: её края поменялись бы местами.
    let whole = |low: Option<Axis>, high: Option<Axis>, limit: u32| match (low, high) {
        (Some(low), Some(high)) => low.index == 0 && high.index == limit - 1,
        _ => false,
    };
    expr.transform(&mut |node| match node {
        Expr::Reference(reference) => {
            let (old, old_end) = (reference.start, reference.end);
            let (mut start, mut end) = (corner(old), old_end.map(corner));
            if let (Some(old_end), Some(end)) = (old_end, &mut end) {
                if whole(old.row, old_end.row, MAX_ROWS) {
                    (start.row, end.row) = (old.row, old_end.row);
                }
                if whole(old.column, old_end.column, MAX_COLUMNS) {
                    (start.column, end.column) = (old.column, old_end.column);
                }
            }
            Expr::Reference(RangeRef {
                start,
                end,
                ..reference
            })
        }
        other => other,
    })
}

#[allow(clippy::option_option)]
fn shift(axis: Option<Axis>, by: i64, limit: u32) -> Option<Option<Axis>> {
    match axis {
        Some(axis) if !axis.absolute => {
            let index = i64::from(axis.index) + by;
            (0..i64::from(limit)).contains(&index).then_some(Some(Axis {
                index: index as u32,
                ..axis
            }))
        }
        other => Some(other),
    }
}

/// Вставка или удаление строк и столбцов.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum StructureEdit {
    InsertRows { at: u32, count: u32 },
    DeleteRows { at: u32, count: u32 },
    InsertColumns { at: u32, count: u32 },
    DeleteColumns { at: u32, count: u32 },
}

impl StructureEdit {
    /// Правка, которая возвращает прежние адреса.
    pub fn inverse(self) -> Self {
        match self {
            Self::InsertRows { at, count } => Self::DeleteRows { at, count },
            Self::DeleteRows { at, count } => Self::InsertRows { at, count },
            Self::InsertColumns { at, count } => Self::DeleteColumns { at, count },
            Self::DeleteColumns { at, count } => Self::InsertColumns { at, count },
        }
    }

    pub fn is_rows(self) -> bool {
        matches!(self, Self::InsertRows { .. } | Self::DeleteRows { .. })
    }

    pub fn is_insertion(self) -> bool {
        matches!(self, Self::InsertRows { .. } | Self::InsertColumns { .. })
    }

    /// Первая затронутая строка или столбец и их число.
    pub fn span(self) -> (u32, u32) {
        match self {
            Self::InsertRows { at, count }
            | Self::DeleteRows { at, count }
            | Self::InsertColumns { at, count }
            | Self::DeleteColumns { at, count } => (at, count),
        }
    }

    fn limit(self) -> u32 {
        if self.is_rows() {
            MAX_ROWS
        } else {
            MAX_COLUMNS
        }
    }

    /// Лежат ли затронутые строки или столбцы на листе.
    pub fn fits(self) -> bool {
        let (at, count) = self.span();
        count > 0 && at.checked_add(count).is_some_and(|end| end <= self.limit())
    }

    /// Новый номер строки или столбца. `None`, если их удалили или сдвинули
    /// за край листа.
    pub fn index(self, index: u32) -> Option<u32> {
        self.bounds(index, index).map(|(low, _)| low)
    }

    /// Новые границы промежутка. Удаление укорачивает его, вставка внутрь
    /// расширяет.
    pub fn bounds(self, low: u32, high: u32) -> Option<(u32, u32)> {
        let (at, count) = self.span();
        if self.is_insertion() {
            insert_span(low, high, at, count, self.limit())
        } else {
            delete_span(low, high, at, count)
        }
    }

    pub fn cell(self, cell: Cell) -> Option<Cell> {
        Some(if self.is_rows() {
            Cell::new(self.index(cell.row)?, cell.column)
        } else {
            Cell::new(cell.row, self.index(cell.column)?)
        })
    }

    /// Область на листе. Целые столбцы при вставке строк остаются целыми.
    pub fn range(self, range: Range) -> Option<Range> {
        let (low, high) = if self.is_rows() {
            (range.start.row, range.end.row)
        } else {
            (range.start.column, range.end.column)
        };
        if low == 0 && high == self.limit() - 1 {
            return Some(range);
        }
        let (low, high) = self.bounds(low, high)?;
        Some(if self.is_rows() {
            Range {
                start: Cell::new(low, range.start.column),
                end: Cell::new(high, range.end.column),
            }
        } else {
            Range {
                start: Cell::new(range.start.row, low),
                end: Cell::new(range.end.row, high),
            }
        })
    }
}

/// Обновляет ссылки после изменения структуры листа `sheet`.
/// `home` — лист, где стоит формула: ссылки без имени листа относятся к нему.
pub fn restructure(expr: Expr, sheet: &str, home: &str, edit: StructureEdit) -> Expr {
    follow(expr, sheet, home, &|reference| {
        restructure_range(reference, edit)
    })
}

/// То же для имени. Относительная ссылка отсчитывается от ячейки, которая
/// пользуется именем, поэтому от правки листа не зависит.
pub fn restructure_name(expr: Expr, sheet: &str, home: &str, edit: StructureEdit) -> Expr {
    follow(expr, sheet, home, &|reference| {
        let end = reference.end.unwrap_or(reference.start);
        let is_absolute = |corner: Corner| {
            let axis = if edit.is_rows() {
                corner.row
            } else {
                corner.column
            };
            axis.is_none_or(|axis| axis.absolute)
        };
        if is_absolute(reference.start) && is_absolute(end) {
            return restructure_range(reference, edit);
        }
        let moved = |mut corner: Corner| {
            let axis = if edit.is_rows() {
                &mut corner.row
            } else {
                &mut corner.column
            };
            if let Some(axis) = axis.as_mut().filter(|axis| axis.absolute) {
                axis.index = edit.index(axis.index)?;
            }
            Some(corner)
        };
        let end = match reference.end {
            Some(end) => Some(moved(end)?),
            None => None,
        };
        Some((moved(reference.start)?, end))
    })
}

/// Записывает ссылки имени так, чтобы они не зависели от ячейки, где имя
/// использовано: адреса абсолютные, лист назван.
pub fn anchor_references(expr: Expr, sheet: &str) -> Expr {
    let fixed = |axis: Option<Axis>| {
        axis.map(|axis| Axis {
            absolute: true,
            ..axis
        })
    };
    let corner = |corner: Corner| Corner {
        row: fixed(corner.row),
        column: fixed(corner.column),
    };
    let own = || {
        Some(SheetSpec {
            book: None,
            first: sheet.to_owned(),
            last: None,
        })
    };
    expr.transform(&mut |node| match node {
        Expr::Reference(reference) => Expr::Reference(RangeRef {
            sheets: reference.sheets.or_else(own),
            start: corner(reference.start),
            end: reference.end.map(corner),
        }),
        other => other,
    })
}

/// Новые углы ссылки. `None` означает, что ячеек больше нет.
type Moved = Option<(Corner, Option<Corner>)>;

fn follow(expr: Expr, sheet: &str, home: &str, change: &dyn Fn(&RangeRef) -> Moved) -> Expr {
    expr.transform(&mut |node| match node {
        Expr::Reference(reference) if targets(reference.sheets.as_ref(), sheet, home) => {
            match change(&reference) {
                Some((start, end)) => Expr::Reference(RangeRef {
                    start,
                    end,
                    ..reference
                }),
                None => Expr::BrokenReference(reference.sheets),
            }
        }
        other => other,
    })
}

fn targets(sheets: Option<&SheetSpec>, sheet: &str, home: &str) -> bool {
    let same = |a: &str, b: &str| a.to_lowercase() == b.to_lowercase();
    match sheets {
        None => same(sheet, home),
        Some(spec) => spec.book.is_none() && spec.last.is_none() && same(&spec.first, sheet),
    }
}

fn restructure_range(reference: &RangeRef, edit: StructureEdit) -> Moved {
    let end = reference.end.unwrap_or(reference.start);
    let (mut start, mut finish) = (reference.start, end);
    let (low, high) = if edit.is_rows() {
        (&mut start.row, &mut finish.row)
    } else {
        (&mut start.column, &mut finish.column)
    };
    if let (Some(low), Some(high)) = (low.as_mut(), high.as_mut()) {
        if low.index > high.index {
            std::mem::swap(low, high);
        }
        let whole = low.index == 0 && high.index == edit.limit() - 1;
        if !whole {
            (low.index, high.index) = edit.bounds(low.index, high.index)?;
        }
    }
    Some((start, reference.end.map(|_| finish)))
}

fn insert_span(low: u32, high: u32, at: u32, count: u32, limit: u32) -> Option<(u32, u32)> {
    let moved = |index: u32| {
        if index >= at {
            index.saturating_add(count)
        } else {
            index
        }
    };
    let (low, high) = (moved(low), moved(high));
    (low < limit).then(|| (low, high.min(limit - 1)))
}

fn delete_span(low: u32, high: u32, at: u32, count: u32) -> Option<(u32, u32)> {
    let end = at.saturating_add(count);
    if low >= at && high < end {
        return None;
    }
    let low = if low >= end { low - count } else { low.min(at) };
    let high = if high >= end {
        high - count
    } else if high >= at {
        at - 1
    } else {
        high
    };
    Some((low, high))
}

/// Меняет имя листа во всех ссылках.
pub fn rename_sheet(expr: Expr, from: &str, to: &str) -> Expr {
    let wanted = from.to_lowercase();
    let update = |sheets: Option<SheetSpec>| {
        sheets.map(|mut spec| {
            if spec.book.is_none() {
                if spec.first.to_lowercase() == wanted {
                    spec.first = to.to_owned();
                }
                if spec
                    .last
                    .as_ref()
                    .is_some_and(|last| last.to_lowercase() == wanted)
                {
                    spec.last = Some(to.to_owned());
                }
            }
            spec
        })
    };
    expr.transform(&mut |node| match node {
        Expr::Reference(reference) => Expr::Reference(RangeRef {
            sheets: update(reference.sheets),
            ..reference
        }),
        Expr::BrokenReference(sheets) => Expr::BrokenReference(update(sheets)),
        Expr::Name { sheets, name } => Expr::Name {
            sheets: update(sheets),
            name,
        },
        other => other,
    })
}
