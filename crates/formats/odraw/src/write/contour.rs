//! Собственный контур: вершины и способ их соединить.

use ro_codecs::bytes::Put;
use ro_shapes::{Geometry, Segment, Shade};

use super::Table;
use crate::id;

/// Длинная сторона координат контура. Больше не помещается в два байта.
const SIDE: f64 = 21_600.0;

/// Виды отрезков: линия, кривая, начало, замыкание и конец части.
const LINE: u16 = 1;
const CURVE: u16 = 1 << 13 | 1;
const MOVE: u16 = 2 << 13;
const CLOSE: u16 = 3 << 13 | 1;
const END: u16 = 4 << 13;
/// Часть без заливки и часть без линии.
const NO_FILL: u16 = 5 << 13 | 10 << 8;
const NO_LINE: u16 = 5 << 13 | 11 << 8;

/// Записывает контур фигуры этого размера в EMU.
pub(super) fn put(geometry: &Geometry, size: (f64, f64), table: &mut Table) {
    let (width, height) = (size.0.max(1.0), size.1.max(1.0));
    let scale = SIDE / width.max(height);
    let outline = geometry.outline_in((width, height), 1.0);
    let mut points = Vec::new();
    let mut segments = Vec::new();
    let mut point = |x: f64, y: f64| {
        let side = |value: f64| {
            let value = (value * scale).round();
            value.clamp(f64::from(i16::MIN), f64::from(i16::MAX)) as i16
        };
        let mut item = side(x).to_le_bytes().to_vec();
        item.put(&side(y).to_le_bytes());
        points.push(item);
    };
    for figure in &outline.figures {
        let mut words = Vec::new();
        for segment in &figure.segments {
            words.push(match segment {
                Segment::Move(x, y) => {
                    point(*x, *y);
                    MOVE
                }
                Segment::Line(x, y) => {
                    point(*x, *y);
                    LINE
                }
                Segment::Cubic([a, b, c, d, e, f]) => {
                    point(*a, *b);
                    point(*c, *d);
                    point(*e, *f);
                    CURVE
                }
                Segment::Close => CLOSE,
            });
        }
        if words.is_empty() {
            continue;
        }
        if figure.shade == Shade::None {
            words.push(NO_FILL);
        }
        if !figure.is_stroked {
            words.push(NO_LINE);
        }
        words.push(END);
        segments.extend(words.into_iter().map(|word| word.to_le_bytes().to_vec()));
    }
    table.set(id::LEFT, 0);
    table.set(id::TOP, 0);
    table.signed(id::RIGHT, (width * scale).round() as i64);
    table.signed(id::BOTTOM, (height * scale).round() as i64);
    // Контур из отрезков разного вида.
    table.set(id::PATH_KIND, 4);
    // Точек больше, чем помещается в счётчик, у настоящих фигур не бывает.
    points.truncate(usize::from(u16::MAX));
    segments.truncate(usize::from(u16::MAX));
    table.array(id::VERTICES, 0xFFF0, &points);
    table.array(id::SEGMENTS, 2, &segments);
}
