//! Таблица PowerPoint 2000 — помеченная группа. Прямоугольники задают
//! ячейки, линии поверх них — границы. Обычные группы не распознаём по виду.

use ro_codecs::bytes::Bytes;
use ro_slides::{Cell, Flow, Frame, Group, Row, Shape, ShapeKind, Table};

use crate::MAX_TABLE_CELLS;

pub(super) fn restore(group: &Group, frame: Frame, heights: &[u8]) -> Option<Table> {
    if group.shapes.len() > MAX_TABLE_CELLS * 5 || frame.width <= 0 || frame.height <= 0 {
        return None;
    }
    let mut input = Bytes::new(heights);
    let count = usize::from(input.u16()?);
    if usize::from(input.u16()?) < count || input.u16()? != 4 || input.len() != 4 * count {
        return None;
    }
    let mut x = Vec::new();
    let mut y = Vec::new();
    let mut cells = Vec::new();
    let mut lines = Vec::new();
    for shape in &group.shapes {
        let own = shape.frame;
        if own.rotation != 0
            || shape.link.is_some()
            || !shape.look.effects.is_empty()
            || shape.holder.is_some()
            || !shape.description.is_empty()
        {
            return None;
        }
        match shape.kind {
            ShapeKind::Figure
                if shape.geometry.is_rectangle()
                    && own.flips == (false, false)
                    && own.width > 0
                    && own.height > 0
                    && shape.body.flow.unwrap_or_default() == Flow::Horizontal =>
            {
                x.extend([own.x, own.x + own.width]);
                y.extend([own.y, own.y + own.height]);
                cells.push(shape);
            }
            ShapeKind::Line
                if shape.text.is_none()
                    && (own.width == 0) != (own.height == 0)
                    && shape.look.line.head.is_none()
                    && shape.look.line.tail.is_none()
                    && matches!(shape.geometry.name(), Some("line" | "lineInv")) =>
            {
                lines.push(shape);
            }
            _ => return None,
        }
    }
    let space = group.space;
    let widths = sizes(&mut x, space.x, space.width)?;
    if widths.len() > 256
        || !(1..=1000).contains(&count)
        || widths.len().checked_mul(count)? > MAX_TABLE_CELLS
    {
        return None;
    }
    let declared: Vec<i32> = (0..count)
        .map(|_| input.i32().filter(|h| *h > 0))
        .collect::<Option<_>>()?;
    let heights = row_sizes(&mut y, space.y, space.height, &declared)?;
    let rows = heights
        .into_iter()
        .map(|height| Row {
            height,
            cells: vec![Cell::default(); widths.len()],
            ..Row::default()
        })
        .collect();
    let mut owners = vec![vec![None; widths.len()]; count];
    let mut table = Table {
        widths,
        rows,
        ..Table::default()
    };
    for shape in cells {
        let area = indices(shape.frame, &x, &y)?;
        place_cell(&mut table, &mut owners, shape, area)?;
    }
    if owners.iter().flatten().any(Option::is_none) {
        return None;
    }
    // В сетке не больше четырёх отрезков на ячейку, даже с двойными краями.
    let mut remaining = count * table.widths.len() * 4;
    for line in lines {
        let [left, top, right, bottom] = indices(line.frame, &x, &y)?;
        remaining = remaining.checked_sub((right - left) + (bottom - top))?;
        place_line(&mut table, &owners, line, [left, top, right, bottom])?;
    }
    table.stretch(frame.width, frame.height);
    Some(table)
}

/// Адрес главной ячейки для каждой точки сетки под объединением.
type Owners = Vec<Option<(usize, usize)>>;

fn place_cell(
    table: &mut Table,
    owners: &mut [Owners],
    shape: &Shape,
    [left, top, right, bottom]: [usize; 4],
) -> Option<()> {
    let wide = (right - left) as u32;
    let tall = (bottom - top) as u32;
    for (row, line) in owners.iter_mut().enumerate().take(bottom).skip(top) {
        for (column, owner) in line.iter_mut().enumerate().take(right).skip(left) {
            if owner.replace((top, left)).is_some() {
                return None;
            }
            let cell = &mut table.rows[row].cells[column];
            cell.is_covered = (row, column) != (top, left);
            cell.span = (
                if column == left { wide } else { 0 },
                if row == top { tall } else { 0 },
            );
        }
    }
    let cell = &mut table.rows[top].cells[left];
    cell.fill = Some(shape.look.fill.clone());
    cell.insets = shape.body.insets.map(|inset| inset.unwrap_or(0));
    cell.anchor = shape.body.anchor.unwrap_or_default();
    cell.text = shape.text.clone().unwrap_or_else(|| Cell::new("").text);
    if !shape.look.line.is_none() {
        cell.borders.fill(Some(shape.look.line.clone()));
    }
    Some(())
}

fn place_line(
    table: &mut Table,
    owners: &[Owners],
    line: &Shape,
    [left, top, right, bottom]: [usize; 4],
) -> Option<()> {
    if left == right {
        for cells in &owners[top..bottom] {
            if left > 0 {
                border(table, cells[left - 1]?, 2, left, (top, bottom), line)?;
            }
            if left < cells.len() {
                border(table, cells[left]?, 0, left, (top, bottom), line)?;
            }
        }
    } else {
        if top > 0 {
            for &owner in &owners[top - 1][left..right] {
                border(table, owner?, 3, top, (left, right), line)?;
            }
        }
        if top < owners.len() {
            for &owner in &owners[top][left..right] {
                border(table, owner?, 1, top, (left, right), line)?;
            }
        }
    }
    Some(())
}

fn sizes(points: &mut Vec<i64>, start: i64, whole: i64) -> Option<Vec<i64>> {
    points.sort_unstable();
    points.dedup();
    if points.len() < 2 || points.first() != Some(&start) || points.last() != Some(&(start + whole))
    {
        return None;
    }
    Some(points.windows(2).map(|p| p[1] - p[0]).collect())
}

/// Строка под сплошным вертикальным объединением не даёт ни одного
/// угла ячейки. Восстанавливаем такие границы только при точном совпадении
/// всех видимых координат и общей высоты с единым масштабом ROW_HEIGHTS.
fn row_sizes(points: &mut Vec<i64>, start: i64, height: i64, declared: &[i32]) -> Option<Vec<i64>> {
    let visible = sizes(points, start, height)?;
    if visible.len() == declared.len() {
        // Без скрытых границ допускается прежнее округление размера ячейки.
        for (&size, &raw) in visible.iter().zip(declared) {
            if (size - super::emu(raw)).abs() > 1588 && (size - i64::from(raw)).abs() > 1 {
                return None;
            }
        }
        return Some(visible);
    }
    if visible.len() > declared.len() {
        return None;
    }
    // Размеры не превышают i32, строк не больше 1000. При пересчёте
    // округляем координаты, а не размеры строк по отдельности.
    let total: i64 = declared.iter().copied().map(i64::from).sum();
    let fine = total == height;
    let mut at = if fine {
        start
    } else {
        (start * 2 + start.signum() * 1587) / 3175
    };
    let position = |value: i64| if fine { value } else { value * 3175 / 2 };
    if position(at) != start || position(at + total) != start + height {
        return None;
    }
    let mut complete = vec![start];
    for &size in declared {
        at += i64::from(size);
        complete.push(position(at));
    }
    if points
        .iter()
        .any(|point| complete.binary_search(point).is_err())
    {
        return None;
    }
    *points = complete;
    Some(points.windows(2).map(|p| p[1] - p[0]).collect())
}

fn indices(own: Frame, x: &[i64], y: &[i64]) -> Option<[usize; 4]> {
    Some([
        x.binary_search(&own.x).ok()?,
        y.binary_search(&own.y).ok()?,
        x.binary_search(&(own.x + own.width)).ok()?,
        y.binary_search(&(own.y + own.height)).ok()?,
    ])
}

/// Линия должна покрывать сторону целиком и не разрезать объединение.
fn border(
    table: &mut Table,
    (row, col): (usize, usize),
    side: usize,
    at: usize,
    (from, to): (usize, usize),
    line: &Shape,
) -> Option<()> {
    let cell = &mut table.rows[row].cells[col];
    let end = col + cell.span.0 as usize;
    let below = row + cell.span.1 as usize;
    let (near, far) = if side.is_multiple_of(2) {
        (row, below)
    } else {
        (col, end)
    };
    if [col, row, end, below][side] != at || near < from || far > to {
        return None;
    }
    let edge = &mut cell.borders[side];
    if edge.as_ref().is_some_and(|known| known != &line.look.line) {
        return None;
    }
    *edge = Some(line.look.line.clone());
    Some(())
}
