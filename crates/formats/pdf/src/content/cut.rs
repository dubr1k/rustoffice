//! Вырезание прямоугольных областей из контуров.
//!
//! Чёрный прямоугольник поверх контура его только прячет. Поэтому точки
//! контура внутри области удаляются из файла.

use hayro_interpret::kurbo::{Affine, BezPath, PathEl, Point, Rect, Shape, flatten};

use super::buried::{inside_pattern, is_pattern};
use super::loose::inverse;
use super::show::digits;
use super::state::Walker;
use super::trace::Layer;
use super::{Obstacle, Part};
use crate::syntax::Operator;

/// Точность замены кривых отрезками, пункты.
const TOLERANCE: f64 = 0.05;

/// Контур, который ещё не нарисован.
struct Open {
    start: usize,
    /// В координатах страницы.
    path: BezPath,
    clip: Option<&'static str>,
    /// Последняя точка в координатах потока: от неё считает оператор `v`.
    at: Point,
}

/// Чем рисуется контур.
#[derive(Clone, Copy, Default)]
struct Use {
    fill: Option<&'static str>,
    is_stroked: bool,
    is_closed: bool,
}

fn paint(name: &[u8]) -> Option<Use> {
    let (fill, is_stroked, is_closed) = match name {
        b"n" => (None, false, false),
        b"S" => (None, true, false),
        b"s" => (None, true, true),
        b"f" | b"F" => (Some("f"), false, false),
        b"f*" => (Some("f*"), false, false),
        b"B" => (Some("f"), true, false),
        b"B*" => (Some("f*"), true, false),
        b"b" => (Some("f"), true, true),
        b"b*" => (Some("f*"), true, true),
        _ => return None,
    };
    Some(Use {
        fill,
        is_stroked,
        is_closed,
    })
}

/// Новые записи контуров потока, которые заходят в области.
pub(super) fn paths(layer: &Layer<'_>, areas: &[Rect]) -> Result<Vec<Part>, Obstacle> {
    let mut walker = Walker::new(layer.start.clone());
    let mut open: Option<Open> = None;
    let mut output = Vec::new();
    // Толщина линии вместе с сохранёнными `q`.
    let (mut width, mut widths) = (1.0, Vec::new());
    for (index, operator) in layer.operators.iter().enumerate() {
        let name = operator.name(&layer.data);
        let place = walker.state.place;
        match name {
            b"q" => widths.push(width),
            b"Q" => width = widths.pop().unwrap_or(width),
            b"w" => {
                let numbers = operator.numbers(&layer.data);
                width = numbers.first().copied().unwrap_or(width);
            }
            b"W" | b"W*" => {
                if let Some(open) = &mut open {
                    open.clip = Some(if name == b"W" { "W n" } else { "W* n" });
                }
            }
            _ => {
                if let Some(used) = paint(name) {
                    if let Some(open) = open.take() {
                        let reach = width.abs() * place.determinant().abs().sqrt() / 2.0;
                        let bounds = open.path.bounding_box();
                        let is_hit = |area: &&Rect| {
                            bounds.x0 - reach < area.x1
                                && bounds.x1 + reach > area.x0
                                && bounds.y0 - reach < area.y1
                                && bounds.y1 + reach > area.y0
                        };
                        let hit: Vec<Rect> = areas.iter().filter(is_hit).copied().collect();
                        if !hit.is_empty() {
                            let state = &walker.state;
                            let own = &layer.resources;
                            let is_buried = used.fill.is_some()
                                && is_pattern(state.fill.as_ref(), own)
                                || used.is_stroked && is_pattern(state.stroke.as_ref(), own);
                            if is_buried {
                                return Err(inside_pattern());
                            }
                            let bytes = redraw(&open, used, &hit, place)?;
                            output.push((open.start..operator.end, bytes));
                        }
                    }
                } else {
                    extend(&mut open, name, operator, &layer.data, place);
                }
            }
        }
        walker.step(&layer.data, index, operator, &layer.resources);
    }
    Ok(output)
}

fn extend(open: &mut Option<Open>, name: &[u8], operator: &Operator, data: &[u8], place: Affine) {
    if !matches!(name, b"m" | b"l" | b"c" | b"v" | b"y" | b"h" | b"re") {
        return;
    }
    let open = open.get_or_insert_with(|| Open {
        start: operator.start,
        path: BezPath::new(),
        clip: None,
        at: Point::ZERO,
    });
    let numbers = operator.numbers(data);
    let path = &mut open.path;
    // Контур без начальной точки рисовать нечем, программы его пропускают.
    if !matches!(name, b"m" | b"re") && path.elements().is_empty() {
        return;
    }
    let on_page = |x: f64, y: f64| place * Point::new(x, y);
    match (name, numbers.as_slice()) {
        (b"m", [x, y]) => {
            path.move_to(on_page(*x, *y));
            open.at = Point::new(*x, *y);
        }
        (b"l", [x, y]) => {
            path.line_to(on_page(*x, *y));
            open.at = Point::new(*x, *y);
        }
        (b"c", [a, b, c, d, x, y]) => {
            path.curve_to(on_page(*a, *b), on_page(*c, *d), on_page(*x, *y));
            open.at = Point::new(*x, *y);
        }
        (b"v", [c, d, x, y]) => {
            let from = on_page(open.at.x, open.at.y);
            path.curve_to(from, on_page(*c, *d), on_page(*x, *y));
            open.at = Point::new(*x, *y);
        }
        (b"y", [a, b, x, y]) => {
            path.curve_to(on_page(*a, *b), on_page(*x, *y), on_page(*x, *y));
            open.at = Point::new(*x, *y);
        }
        (b"h", _) => path.close_path(),
        (b"re", [x, y, width, height]) => {
            path.move_to(on_page(*x, *y));
            path.line_to(on_page(x + width, *y));
            path.line_to(on_page(x + width, y + height));
            path.line_to(on_page(*x, y + height));
            path.close_path();
            open.at = Point::new(*x, *y);
        }
        _ => {}
    }
}

fn redraw(open: &Open, used: Use, areas: &[Rect], place: Affine) -> Result<Vec<u8>, Obstacle> {
    let back = inverse(place)?;
    let parts = subpaths(&open.path);
    let mut output = String::new();
    let filled = |output: &mut String| {
        for part in &parts {
            match touches(part, areas) {
                false => curves(output, part, back),
                true => {
                    for ring in outside(points(part), areas) {
                        polyline(output, &ring, true, back);
                    }
                }
            }
        }
    };
    if let Some(fill) = used.fill {
        let start = output.len();
        filled(&mut output);
        if output.len() > start {
            output.push_str(fill);
            output.push(' ');
        }
    }
    if used.is_stroked {
        let start = output.len();
        for (number, part) in parts.iter().enumerate() {
            let is_last = number + 1 == parts.len();
            let is_closed = used.is_closed && is_last || is_ring(part);
            if !touches(part, areas) {
                curves(&mut output, part, back);
                if is_closed && !is_ring(part) {
                    output.push_str("h ");
                }
                continue;
            }
            let mut line = points(part);
            if is_closed && let Some(first) = line.first().copied() {
                line.push(first);
            }
            for piece in pieces(line, areas) {
                polyline(&mut output, &piece, false, back);
            }
        }
        if output.len() > start {
            output.push_str("S ");
        }
    }
    if let Some(clip) = open.clip {
        let start = output.len();
        filled(&mut output);
        if output.len() == start {
            // Пустая вырезка прячет всё, как и прежняя вне области.
            output.push_str("0 0 0 0 re ");
        }
        output.push_str(clip);
    }
    Ok(output.into_bytes())
}

/// Части контура, каждая со своей начальной точкой.
fn subpaths(path: &BezPath) -> Vec<Vec<PathEl>> {
    let mut output: Vec<Vec<PathEl>> = Vec::new();
    let mut first = Point::ZERO;
    let mut is_done = false;
    for element in path.elements() {
        if let PathEl::MoveTo(point) = element {
            first = *point;
            output.push(vec![*element]);
        } else {
            if is_done {
                // После замыкания перо стоит в начале прежней части.
                output.push(vec![PathEl::MoveTo(first)]);
            }
            if let Some(last) = output.last_mut() {
                last.push(*element);
            }
        }
        is_done = matches!(element, PathEl::ClosePath);
    }
    output.retain(|part| part.len() > 1);
    output
}

fn is_ring(part: &[PathEl]) -> bool {
    matches!(part.last(), Some(PathEl::ClosePath))
}

fn touches(part: &[PathEl], areas: &[Rect]) -> bool {
    let bounds = BezPath::from_vec(part.to_vec()).bounding_box();
    areas.iter().any(|area| {
        bounds.x0 <= area.x1 && bounds.x1 >= area.x0 && bounds.y0 <= area.y1 && bounds.y1 >= area.y0
    })
}

/// Вершины после замены кривых отрезками.
fn points(part: &[PathEl]) -> Vec<Point> {
    let mut output = Vec::new();
    flatten(part.iter().copied(), TOLERANCE, |element| match element {
        PathEl::MoveTo(point) | PathEl::LineTo(point) => output.push(point),
        _ => {}
    });
    output
}

/// Полуплоскость: ось, граница и сторона, которая остаётся.
type Side = (bool, f64, bool);

/// Многоугольник без областей. Вокруг области четыре выпуклые части страницы,
/// в каждой остаётся своя доля.
fn outside(ring: Vec<Point>, areas: &[Rect]) -> Vec<Vec<Point>> {
    let mut rings = vec![ring];
    for area in areas {
        let above: [Side; 1] = [(false, area.y0, false)];
        let below: [Side; 1] = [(false, area.y1, true)];
        let middle = [(false, area.y0, true), (false, area.y1, false)];
        let left = [middle[0], middle[1], (true, area.x0, false)];
        let right = [middle[0], middle[1], (true, area.x1, true)];
        let around: [&[Side]; 4] = [&above, &below, &left, &right];
        let mut kept = Vec::new();
        for ring in &rings {
            for sides in around {
                let cut = sides
                    .iter()
                    .fold(ring.clone(), |ring, side| half(&ring, *side));
                if cut.len() > 2 {
                    kept.push(cut);
                }
            }
        }
        rings = kept;
    }
    rings
}

/// Доля многоугольника по одну сторону прямой.
fn half(ring: &[Point], (is_x, edge, is_more): Side) -> Vec<Point> {
    let far = |point: Point| {
        let value = if is_x { point.x } else { point.y } - edge;
        if is_more { value } else { -value }
    };
    let mut output = Vec::with_capacity(ring.len() + 2);
    let next = ring.iter().cycle().skip(1);
    for (from, to) in ring.iter().zip(next) {
        let (a, b) = (far(*from), far(*to));
        if a >= 0.0 {
            output.push(*from);
        }
        if (a >= 0.0) != (b >= 0.0) {
            output.push(from.lerp(*to, a / (a - b)));
        }
    }
    output
}

/// Линия без тех отрезков, которые проходят внутри областей.
fn pieces(line: Vec<Point>, areas: &[Rect]) -> Vec<Vec<Point>> {
    let mut lines = vec![line];
    for area in areas {
        let mut kept = Vec::new();
        for line in lines {
            let mut current: Vec<Point> = Vec::new();
            for pair in line.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                if current.is_empty() {
                    current.push(from);
                }
                let Some((enter, leave)) = inside(from, to, area) else {
                    current.push(to);
                    continue;
                };
                if enter > 0.0 {
                    current.push(from.lerp(to, enter));
                }
                kept.push(std::mem::take(&mut current));
                if leave < 1.0 {
                    current = vec![from.lerp(to, leave), to];
                }
            }
            kept.push(current);
        }
        kept.retain(|line| line.len() > 1);
        lines = kept;
    }
    lines
}

/// Доли отрезка, между которыми он лежит в области.
fn inside(from: Point, to: Point, area: &Rect) -> Option<(f64, f64)> {
    let (mut enter, mut leave) = (0.0_f64, 1.0_f64);
    let way = to - from;
    for (start, step, low, high) in [
        (from.x, way.x, area.x0, area.x1),
        (from.y, way.y, area.y0, area.y1),
    ] {
        if step.abs() < 1e-12 {
            if start <= low || start >= high {
                return None;
            }
            continue;
        }
        let (a, b) = ((low - start) / step, (high - start) / step);
        enter = enter.max(a.min(b));
        leave = leave.min(a.max(b));
    }
    (enter < leave).then_some((enter, leave))
}

fn dot(output: &mut String, point: Point, back: Affine) {
    let point = back * point;
    output.push_str(&digits(point.x));
    output.push(' ');
    output.push_str(&digits(point.y));
    output.push(' ');
}

fn polyline(output: &mut String, line: &[Point], is_ring: bool, back: Affine) {
    for (index, point) in line.iter().enumerate() {
        dot(output, *point, back);
        output.push_str(if index == 0 { "m " } else { "l " });
    }
    if is_ring {
        output.push_str("h ");
    }
}

/// Нетронутая часть контура, с кривыми.
fn curves(output: &mut String, part: &[PathEl], back: Affine) {
    for element in part {
        match element {
            PathEl::MoveTo(to) => {
                dot(output, *to, back);
                output.push_str("m ");
            }
            PathEl::LineTo(to) => {
                dot(output, *to, back);
                output.push_str("l ");
            }
            PathEl::CurveTo(a, b, to) => {
                for point in [a, b, to] {
                    dot(output, *point, back);
                }
                output.push_str("c ");
            }
            // Таких кривых в PDF нет, контур их не содержит.
            PathEl::QuadTo(..) => {}
            PathEl::ClosePath => output.push_str("h "),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn square(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Point> {
        [(x0, y0), (x1, y0), (x1, y1), (x0, y1)]
            .map(Point::from)
            .to_vec()
    }

    fn size(rings: &[Vec<Point>]) -> f64 {
        let area = |ring: &Vec<Point>| {
            let next = ring.iter().cycle().skip(1);
            let doubled: f64 = ring
                .iter()
                .zip(next)
                .map(|(a, b)| a.x * b.y - b.x * a.y)
                .sum();
            doubled / 2.0
        };
        rings.iter().map(area).sum()
    }

    #[test]
    fn the_hole_leaves_the_rest_of_the_shape() {
        let hole = Rect::new(2.0, 2.0, 4.0, 5.0);
        let rest = outside(square(0.0, 0.0, 10.0, 10.0), &[hole]);
        assert!((size(&rest) - 94.0).abs() < 1e-9, "{rest:?}");
        let all = outside(square(2.5, 2.5, 3.0, 3.0), &[hole]);
        assert!(all.is_empty(), "{all:?}");
    }

    #[test]
    fn a_line_breaks_at_the_area() {
        let area = Rect::new(2.0, -1.0, 4.0, 1.0);
        let line = vec![Point::new(0.0, 0.0), Point::new(10.0, 0.0)];
        let rest = pieces(line, &[area]);
        let ends: Vec<(f64, f64)> = rest
            .iter()
            .map(|line| (line[0].x, line[line.len() - 1].x))
            .collect();
        assert_eq!(ends, [(0.0, 2.0), (4.0, 10.0)]);
    }
}
