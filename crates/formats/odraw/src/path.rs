//! Собственный контур фигуры: вершины и способ их соединить.

use std::sync::Arc;

use ro_codecs::bytes::Bytes;
use ro_shapes::{Definition, Geometry, PathDefinition, Shade, Step};

use crate::{Properties, id};

/// Доля радиуса, с которой кривая Безье повторяет четверть окружности.
const ROUND: f64 = 0.552_284_75;
/// Сторона собственных координат, если она не записана.
const SIDE: i32 = 21_600;

/// Элементы массива с общим размером.
pub(crate) fn elements(data: &[u8]) -> Vec<&[u8]> {
    let mut input = Bytes::new(data);
    let Some((count, _, size)) = input
        .u16()
        .zip(input.u16())
        .zip(input.u16())
        .map(|((count, room), size)| (count, room, size))
    else {
        return Vec::new();
    };
    let size = if size == 0xFFF0 { 4 } else { usize::from(size) };
    let mut output = Vec::new();
    for _ in 0..count {
        match input.take(size) {
            Some(item) if size > 0 => output.push(item),
            _ => break,
        }
    }
    output
}

type Point = (f64, f64);

/// Вершины. `None` — контур задан формулами: такие рисует только сама
/// готовая фигура.
fn vertices(own: &Properties) -> Option<Vec<Point>> {
    let origin = |id: u16| f64::from(own.signed(id).unwrap_or(0));
    let (left, top) = (origin(id::LEFT), origin(id::TOP));
    let points = elements(own.data(id::VERTICES)?).into_iter().map(|item| {
        let mut input = Bytes::new(item);
        let (x, y) = if item.len() >= 8 {
            let (x, y) = (input.i32()?, input.i32()?);
            // Старшие биты отмечают номер формулы.
            let is_formula = |value: i32| (value as u32) >> 16 == 0x8000;
            if is_formula(x) || is_formula(y) {
                return None;
            }
            (f64::from(x), f64::from(y))
        } else {
            (f64::from(input.i16()?), f64::from(input.i16()?))
        };
        Some((x - left, y - top))
    });
    let points: Option<Vec<Point>> = points.collect();
    points.filter(|points| points.len() > 1)
}

struct Pen {
    points: std::vec::IntoIter<Point>,
    current: Point,
    paths: Vec<PathDefinition>,
    steps: Vec<Step>,
    is_filled: bool,
    is_stroked: bool,
    size: (i64, i64),
}

fn text(point: Point) -> [String; 2] {
    [point.0, point.1].map(|value| (value.round() as i64).to_string())
}

impl Pen {
    fn next(&mut self) -> Option<Point> {
        let point = self.points.next()?;
        self.current = point;
        Some(point)
    }

    fn cubic(&mut self, first: Point, second: Point, end: Point) {
        let ([a, b], [c, d], [e, f]) = (text(first), text(second), text(end));
        self.steps.push(Step::Cubic([a, b, c, d, e, f]));
        self.current = end;
    }

    fn line(&mut self) {
        if let Some(point) = self.next() {
            self.steps.push(Step::Line(text(point)));
        }
    }

    fn curve(&mut self) {
        let points = (self.points.next(), self.points.next(), self.points.next());
        if let (Some(first), Some(second), Some(end)) = points {
            self.cubic(first, second, end);
        }
    }

    /// Четверть эллипса. `is_level` — начало идёт вдоль горизонтали.
    fn quarter(&mut self, is_level: bool) {
        let from = self.current;
        let Some(to) = self.points.next() else {
            return;
        };
        let (dx, dy) = ((to.0 - from.0) * ROUND, (to.1 - from.1) * ROUND);
        let (first, second) = if is_level {
            ((from.0 + dx, from.1), (to.0, to.1 - dy))
        } else {
            ((from.0, from.1 + dy), (to.0 - dx, to.1))
        };
        self.cubic(first, second, to);
    }

    /// Заканчивает часть: у следующей свои заливка и линия.
    fn finish(&mut self) {
        let steps = std::mem::take(&mut self.steps);
        if !steps.is_empty() {
            self.paths.push(PathDefinition {
                width: Some(self.size.0),
                height: Some(self.size.1),
                shade: if self.is_filled {
                    Shade::Normal
                } else {
                    Shade::None
                },
                is_stroked: self.is_stroked,
                steps,
            });
        }
        self.is_filled = true;
        self.is_stroked = true;
    }

    fn escape(&mut self, code: u16, count: u16) {
        match code {
            7 | 8 => {
                for at in 0..count {
                    // Четверти чередуют направление.
                    self.quarter((code == 7) == (at % 2 == 0));
                }
            }
            10 => self.is_filled = false,
            11 => self.is_stroked = false,
            1..=6 | 9 => {
                for _ in 0..count {
                    self.points.next();
                }
            }
            _ => {}
        }
    }
}

/// Контур, который нарисовал пользователь.
pub(crate) fn custom(own: &Properties) -> Option<Geometry> {
    let points = vertices(own)?;
    let side = |low: u16, high: u16| {
        let high = own.signed(high).unwrap_or(SIDE);
        let size = i64::from(high) - i64::from(own.signed(low).unwrap_or(0));
        size.max(1)
    };
    let count = points.len();
    let mut pen = Pen {
        points: points.into_iter(),
        current: (0.0, 0.0),
        paths: Vec::new(),
        steps: Vec::new(),
        is_filled: true,
        is_stroked: true,
        size: (side(id::LEFT, id::RIGHT), side(id::TOP, id::BOTTOM)),
    };
    let segments = own.data(id::SEGMENTS).map(elements).unwrap_or_default();
    if segments.is_empty() {
        let kind = own.number(id::PATH_KIND).unwrap_or(1);
        if let Some(start) = pen.next() {
            pen.steps.push(Step::Move(text(start)));
        }
        match kind {
            2 | 3 => (0..count / 3).for_each(|_| pen.curve()),
            _ => (1..count).for_each(|_| pen.line()),
        }
        if matches!(kind, 1 | 3) {
            pen.steps.push(Step::Close);
        }
    }
    for segment in segments {
        let Some(word) = Bytes::new(segment).u16() else {
            break;
        };
        let repeats = word & 0x1FFF;
        match word >> 13 {
            0 => (0..repeats.max(1)).for_each(|_| pen.line()),
            1 => (0..repeats.max(1)).for_each(|_| pen.curve()),
            2 => {
                if let Some(point) = pen.next() {
                    pen.steps.push(Step::Move(text(point)));
                }
            }
            3 => pen.steps.push(Step::Close),
            4 => pen.finish(),
            _ => pen.escape(repeats >> 8, repeats & 0xFF),
        }
    }
    pen.finish();
    let definition = Definition {
        paths: pen.paths,
        ..Definition::default()
    };
    (!definition.paths.is_empty()).then(|| Geometry::Custom(Arc::new(definition)))
}
