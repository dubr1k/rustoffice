//! Контур фигуры: готовый вид iWork или собственная кривая.

use std::f64::consts::TAU;
use std::sync::Arc;

use ro_shapes::{Definition, Geometry, PathDefinition, Shade, Step};

use crate::file::Message;

/// Точка контура.
type Point = (f64, f64);

/// Точность координат собственного контура.
const SCALE: f64 = 1000.0;
/// Узлов у контура бывает много, но не миллионы.
const MAX_STEPS: usize = 200_000;
const MAX_CORNERS: f64 = 200.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Move {
    Start(Point),
    Line(Point),
    Quadratic(Point, Point),
    Cubic(Point, Point, Point),
    Close,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Outline {
    pub geometry: Geometry,
    /// Собственный размер контура в пунктах.
    pub size: Option<Point>,
    pub is_line: bool,
    pub flips: (bool, bool),
}

impl Default for Outline {
    fn default() -> Self {
        Self {
            geometry: Geometry::preset("rect"),
            size: None,
            is_line: false,
            flips: (false, false),
        }
    }
}

pub fn point(own: Message) -> Option<Point> {
    let limited = |field: u64| {
        let own = own.float(field).unwrap_or(0.0);
        (own.abs() < 1e6).then_some(own)
    };
    Some((limited(1)?, limited(2)?))
}

fn size(own: Message, field: u64) -> Option<Point> {
    let own = own.message(field).and_then(point)?;
    (own.0 > 0.0 && own.1 > 0.0).then_some(own)
}

fn preset(name: &str, adjust: &[(&str, f64)]) -> Geometry {
    let adjust = adjust.iter();
    Geometry::Preset {
        name: name.to_owned(),
        adjust: adjust
            .map(|(name, share)| {
                let value = (share * 100_000.0).clamp(-1e9, 1e9).round() as i64;
                ((*name).to_owned(), value)
            })
            .collect(),
    }
}

/// Контур из описания. `shown` — размер фигуры, если своего у контура нет.
pub fn read(own: Message, shown: Point) -> Outline {
    let flips = (own.flag(1).unwrap_or(false), own.flag(2).unwrap_or(false));
    let found = if let Some(own) = own.message(3) {
        arrow(own, shown)
    } else if let Some(own) = own.message(4) {
        regular(own, shown)
    } else if let Some(own) = own.message(5) {
        curve(own)
    } else if let Some(own) = own.message(6) {
        callout(own, shown)
    } else if let Some(own) = own.path(&[7, 1]) {
        connection(own)
    } else {
        own.message(8).and_then(editable)
    };
    let mut found = found.unwrap_or_default();
    found.flips = (found.flips.0 != flips.0, found.flips.1 != flips.1);
    found
}

fn sized(geometry: Geometry, size: Option<Point>) -> Outline {
    Outline {
        geometry,
        size,
        ..Outline::default()
    }
}

fn arrow(own: Message, shown: Point) -> Option<Outline> {
    let size = size(own, 3);
    let (width, height) = size.unwrap_or(shown);
    let (x, y) = own.message(2).and_then(point)?;
    let short = width.min(height).max(0.01);
    let arrow = |name: &str| {
        // Толщина ножки — то, что осталось от высоты между отступами.
        let shaft = (1.0 - 2.0 * y).clamp(0.0, 1.0);
        preset(name, &[("adj1", shaft), ("adj2", (x / short).max(0.0))])
    };
    let geometry = match own.number(1).unwrap_or(0) {
        0 => arrow("leftArrow"),
        1 => arrow("rightArrow"),
        10 => arrow("leftRightArrow"),
        100 if (3.0..=MAX_CORNERS).contains(&x) => star(x.round() as u32, Some(y)),
        200 => Geometry::preset("plus"),
        _ => return None,
    };
    Some(sized(geometry, size))
}

fn regular(own: Message, shown: Point) -> Option<Outline> {
    let size = size(own, 3);
    let (width, height) = size.unwrap_or(shown);
    let short = width.min(height).max(0.01);
    let value = own.float(2).unwrap_or(0.0);
    let geometry = match own.number(1).unwrap_or(0) {
        0 if value <= 0.0 => Geometry::preset("rect"),
        0 => preset("roundRect", &[("adj", (value / short).min(0.5))]),
        1 if (3.0..=MAX_CORNERS).contains(&value) => star(value.round() as u32, None),
        2 => {
            let share = if value > 1.0 { value / short } else { value };
            preset("chevron", &[("adj", share.max(0.0))])
        }
        _ => return None,
    };
    Some(sized(geometry, size))
}

/// Правильный многоугольник, а с внутренним радиусом — звезда.
fn star(corners: u32, inner: Option<f64>) -> Geometry {
    let turn = TAU / f64::from(corners);
    let place = |angle: f64, radius: f64| {
        let (sin, cos) = angle.sin_cos();
        (0.5 + sin * radius / 2.0, 0.5 - cos * radius / 2.0)
    };
    let mut moves = Vec::new();
    for corner in 0..corners {
        let angle = turn * f64::from(corner);
        let point = place(angle, 1.0);
        moves.push(match moves.is_empty() {
            true => Move::Start(point),
            false => Move::Line(point),
        });
        if let Some(inner) = inner {
            let inner = inner.clamp(0.0, 1.0);
            moves.push(Move::Line(place(angle + turn / 2.0, inner)));
        }
    }
    moves.push(Move::Close);
    custom(&moves, (0.0, 0.0), (1.0, 1.0))
}

fn callout(own: Message, shown: Point) -> Option<Outline> {
    let size = size(own, 1);
    let (width, height) = size.unwrap_or(shown);
    if width <= 0.0 || height <= 0.0 {
        return None;
    }
    let (x, y) = own.message(2).and_then(point)?;
    let radius = own.float(4).unwrap_or(0.0).max(0.0);
    let geometry = preset(
        "wedgeRoundRectCallout",
        &[
            ("adj1", x / width - 0.5),
            ("adj2", y / height - 0.5),
            ("adj3", (radius / width.min(height)).min(0.5)),
        ],
    );
    Some(sized(geometry, size))
}

fn moves(path: Message) -> Option<Vec<Move>> {
    let mut output = Vec::new();
    for own in path.messages(1).take(MAX_STEPS) {
        let points: Vec<Point> = own.messages(2).filter_map(point).collect();
        let next = match (own.number(1)?, points.as_slice()) {
            (1, [to, ..]) => Move::Start(*to),
            (2, [to, ..]) => Move::Line(*to),
            (3, [a, to, ..]) => Move::Quadratic(*a, *to),
            (4, [a, b, to, ..]) => Move::Cubic(*a, *b, *to),
            (5, _) => Move::Close,
            _ => return None,
        };
        // Контур начинается с перемещения. После последнего замыкания iWork
        // ставит ещё одно, лишнее.
        if output.is_empty() && !matches!(next, Move::Start(_)) {
            return None;
        }
        output.push(next);
    }
    while matches!(output.last(), Some(Move::Start(_))) {
        output.pop();
    }
    (!output.is_empty()).then_some(output)
}

fn end(own: &Move) -> Option<Point> {
    match own {
        Move::Start(to) | Move::Line(to) | Move::Quadratic(_, to) | Move::Cubic(_, _, to) => {
            Some(*to)
        }
        Move::Close => None,
    }
}

/// Левый верхний угол и размер по узлам контура.
fn bounds(moves: &[Move]) -> (Point, Point) {
    let mut points = moves.iter().filter_map(end);
    let first = points.next().unwrap_or_default();
    let (low, high) = points.fold((first, first), |(low, high), own| {
        (
            (low.0.min(own.0), low.1.min(own.1)),
            (high.0.max(own.0), high.1.max(own.1)),
        )
    });
    (low, (high.0 - low.0, high.1 - low.1))
}

fn curve(own: Message) -> Option<Outline> {
    traced(&moves(own.message(3)?)?, size(own, 2))
}

fn traced(moves: &[Move], natural: Option<Point>) -> Option<Outline> {
    let (start, extent) = bounds(moves);
    if let Some(line) = straight(moves, natural) {
        return Some(line);
    }
    // Контур почти всегда занимает весь свой размер. Если нет, верить надо
    // узлам.
    let is_near = |own: f64, whole: f64| (own - whole).abs() <= whole * 0.02 + 0.01;
    let fits = natural.filter(|whole| {
        let right = start.0 + extent.0;
        let bottom = start.1 + extent.1;
        start.0.abs() < 0.01 + whole.0 * 0.02
            && start.1.abs() < 0.01 + whole.1 * 0.02
            && is_near(right, whole.0)
            && is_near(bottom, whole.1)
    });
    let (origin, whole) = match fits {
        Some(whole) => ((0.0, 0.0), whole),
        None => (start, (extent.0.max(0.01), extent.1.max(0.01))),
    };
    let geometry =
        known(moves, start, extent).map_or_else(|| custom(moves, origin, whole), Geometry::preset);
    Some(sized(geometry, natural.or(Some(whole))))
}

/// Отрезок из двух точек. Его направление передают отражения.
fn straight(moves: &[Move], natural: Option<Point>) -> Option<Outline> {
    let [Move::Start(from), Move::Line(to)] = moves else {
        return None;
    };
    Some(Outline {
        geometry: Geometry::preset("line"),
        size: natural.or(Some(((to.0 - from.0).abs(), (to.1 - from.1).abs()))),
        is_line: true,
        flips: (to.0 < from.0, to.1 < from.1),
    })
}

/// Прямоугольник и овал iWork записывает кривыми.
fn known(moves: &[Move], start: Point, extent: Point) -> Option<&'static str> {
    let ends: Vec<Point> = moves.iter().filter_map(end).collect();
    if extent.0 <= 0.0 || extent.1 <= 0.0 || !(4..=5).contains(&ends.len()) {
        return None;
    }
    let shares = ends
        .iter()
        .map(|own| ((own.0 - start.0) / extent.0, (own.1 - start.1) / extent.1));
    let shares: Vec<Point> = shares.collect();
    let is = |own: f64, wanted: f64| (own - wanted).abs() < 0.01;
    let is_corner =
        |own: &Point| (is(own.0, 0.0) || is(own.0, 1.0)) && (is(own.1, 0.0) || is(own.1, 1.0));
    let is_middle = |own: &Point| {
        (is(own.0, 0.5) && (is(own.1, 0.0) || is(own.1, 1.0)))
            || (is(own.1, 0.5) && (is(own.0, 0.0) || is(own.0, 1.0)))
    };
    let is_closed = matches!(moves.last(), Some(Move::Close)) || ends.first() == ends.last();
    let lines = moves.iter().filter(|own| matches!(own, Move::Line(_)));
    let curves = moves.iter().filter(|own| matches!(own, Move::Cubic(..)));
    // Соседние углы отличаются одной координатой, иначе это «песочные часы».
    let is_walk = shares
        .windows(2)
        .all(|own| is(own[0].0, own[1].0) != is(own[0].1, own[1].1));
    if !is_closed {
        None
    } else if lines.count() >= 3 && shares.iter().all(is_corner) && is_walk {
        Some("rect")
    } else if curves.count() == 4 && shares.iter().all(is_middle) {
        Some("ellipse")
    } else {
        None
    }
}

fn custom(moves: &[Move], origin: Point, whole: Point) -> Geometry {
    let text = |own: f64, start: f64| (((own - start) * SCALE).round() as i64).to_string();
    let pair = |own: &Point| [text(own.0, origin.0), text(own.1, origin.1)];
    let steps = moves.iter().map(|own| match own {
        Move::Start(to) => Step::Move(pair(to)),
        Move::Line(to) => Step::Line(pair(to)),
        Move::Quadratic(a, to) => {
            let ([ax, ay], [x, y]) = (pair(a), pair(to));
            Step::Quadratic([ax, ay, x, y])
        }
        Move::Cubic(a, b, to) => {
            let ([ax, ay], [bx, by], [x, y]) = (pair(a), pair(b), pair(to));
            Step::Cubic([ax, ay, bx, by, x, y])
        }
        Move::Close => Step::Close,
    });
    let is_closed = moves.contains(&Move::Close);
    let side = |own: f64| Some(((own * SCALE).round() as i64).max(1));
    Geometry::Custom(Arc::new(Definition {
        paths: vec![PathDefinition {
            width: side(whole.0),
            height: side(whole.1),
            shade: match is_closed {
                true => Shade::Normal,
                false => Shade::None,
            },
            is_stroked: true,
            steps: steps.collect(),
        }],
        ..Definition::default()
    }))
}

/// Соединитель: начало, изгиб и конец.
fn connection(own: Message) -> Option<Outline> {
    let path = own.message(3)?;
    let points: Vec<Point> = path
        .messages(1)
        .filter_map(|own| own.message(2).and_then(point))
        .collect();
    let (from, to) = (*points.first()?, *points.last()?);
    let middle = points.get(1).filter(|_| points.len() > 2);
    let is_bent = middle.is_some_and(|own| {
        let across = (to.0 - from.0) * (own.1 - from.1) - (to.1 - from.1) * (own.0 - from.0);
        across.abs() > 1.0
    });
    let moves = match middle.filter(|_| is_bent) {
        // Кривая проходит через среднюю точку, а не тянется к ней.
        Some(own) => {
            let pull = |own: f64, a: f64, b: f64| 2.0 * own - (a + b) / 2.0;
            let control = (pull(own.0, from.0, to.0), pull(own.1, from.1, to.1));
            vec![Move::Start(from), Move::Quadratic(control, to)]
        }
        None => vec![Move::Start(from), Move::Line(to)],
    };
    let mut outline = traced(&moves, size(own, 2))?;
    outline.is_line = true;
    Some(outline)
}

/// Контур, который человек правил по узлам.
fn editable(own: Message) -> Option<Outline> {
    let mut moves = Vec::new();
    for part in own.messages(1) {
        let nodes: Vec<[Point; 3]> = part
            .messages(1)
            .take(MAX_STEPS)
            .filter_map(|own| {
                let node = own.message(2).and_then(point)?;
                let near = |field: u64| own.message(field).and_then(point).unwrap_or(node);
                Some([near(1), node, near(3)])
            })
            .collect();
        let Some(first) = nodes.first() else {
            continue;
        };
        moves.push(Move::Start(first[1]));
        let is_closed = part.flag(2).unwrap_or(false);
        let last = is_closed.then_some(first);
        for (from, to) in nodes.iter().zip(nodes.iter().skip(1).chain(last)) {
            moves.push(match from[1] == from[2] && to[0] == to[1] {
                true => Move::Line(to[1]),
                false => Move::Cubic(from[2], to[0], to[1]),
            });
        }
        if is_closed {
            moves.push(Move::Close);
        }
    }
    (moves.len() > 1).then(|| traced(&moves, size(own, 2)))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_and_ovals_are_recognized() {
        let corners = [
            Move::Start((0.0, 0.0)),
            Move::Line((100.0, 0.0)),
            Move::Line((100.0, 50.0)),
            Move::Line((0.0, 50.0)),
            Move::Close,
        ];
        let own = traced(&corners, Some((100.0, 50.0))).unwrap();
        assert!(own.geometry.is_rectangle());
        let crossed = [corners[0], corners[2], corners[1], corners[3], corners[4]];
        let own = traced(&crossed, Some((100.0, 50.0))).unwrap();
        assert_eq!(own.geometry.name(), None);
    }

    #[test]
    fn a_segment_keeps_its_direction() {
        let own = [Move::Start((10.0, 0.0)), Move::Line((0.0, 20.0))];
        let own = traced(&own, None).unwrap();
        assert!(own.is_line);
        assert_eq!((own.size, own.flips), (Some((10.0, 20.0)), (true, false)));
    }
}
