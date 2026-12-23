//! Пути SVG: контур линий, многоугольников и свободных фигур.

use std::sync::Arc;

use ro_shapes::{Definition, Geometry, PathDefinition, Segment, Shade, Step};

/// Больше точек в одном контуре не бывает у настоящих рисунков.
const MAX_POINTS: usize = 200_000;
/// Во столько раз увеличиваются координаты: в модели они целые.
const FINE: f64 = 100.0;

/// Готовый контур в координатах `view`: левый, верхний край и размеры.
pub(crate) fn custom(
    figures: &[(Vec<Segment>, Shade, bool)],
    view: [f64; 4],
    text: Option<[String; 4]>,
) -> Option<Geometry> {
    let [left, top, width, height] = view;
    if !(width > 0.0 && height > 0.0) {
        return None;
    }
    // Мелкие координаты увеличиваются, чтобы целые числа их не огрубили.
    let scale = if width.max(height) < 100_000.0 {
        FINE
    } else {
        1.0
    };
    let at = |x: f64, y: f64| {
        let word = |value: f64| ((value * scale).round() as i64).to_string();
        [word(x - left), word(y - top)]
    };
    let paths = figures.iter().filter(|(own, ..)| !own.is_empty());
    let paths = paths.map(|(segments, shade, is_stroked)| PathDefinition {
        width: Some((width * scale).round() as i64),
        height: Some((height * scale).round() as i64),
        shade: *shade,
        is_stroked: *is_stroked,
        steps: segments
            .iter()
            .map(|segment| match segment {
                Segment::Move(x, y) => Step::Move(at(*x, *y)),
                Segment::Line(x, y) => Step::Line(at(*x, *y)),
                Segment::Cubic([a, b, c, d, x, y]) => {
                    let ([a, b], [c, d], [x, y]) = (at(*a, *b), at(*c, *d), at(*x, *y));
                    Step::Cubic([a, b, c, d, x, y])
                }
                Segment::Close => Step::Close,
            })
            .collect(),
    });
    let paths: Vec<PathDefinition> = paths.collect();
    (!paths.is_empty()).then(|| {
        Geometry::Custom(Arc::new(Definition {
            text,
            paths,
            ..Definition::default()
        }))
    })
}

/// Точки ломаной: `0,0 100,50`.
pub(crate) fn polygon(points: &str, is_closed: bool) -> Vec<Segment> {
    let numbers = points.split(|symbol: char| symbol == ',' || symbol.is_ascii_whitespace());
    let numbers = numbers.filter_map(|word| word.parse::<f64>().ok());
    let numbers: Vec<f64> = numbers.take(MAX_POINTS * 2).collect();
    let (pairs, _) = numbers.as_chunks::<2>();
    let mut output: Vec<Segment> = pairs
        .iter()
        .enumerate()
        .map(|(index, [x, y])| match index {
            0 => Segment::Move(*x, *y),
            _ => Segment::Line(*x, *y),
        })
        .collect();
    if is_closed && !output.is_empty() {
        output.push(Segment::Close);
    }
    output
}

/// Числа записаны слитно: `m10-20.5.5`.
struct Numbers<'a> {
    rest: &'a str,
}

impl Numbers<'_> {
    fn skip(&mut self) {
        let is_gap = |symbol: char| symbol == ',' || symbol.is_ascii_whitespace();
        self.rest = self.rest.trim_start_matches(is_gap);
    }

    fn command(&mut self) -> Option<char> {
        self.skip();
        let own = self.rest.chars().next().filter(char::is_ascii_alphabetic)?;
        self.rest = &self.rest[1..];
        Some(own)
    }

    fn next(&mut self) -> Option<f64> {
        self.skip();
        let bytes = self.rest.as_bytes();
        let mut end = usize::from(matches!(bytes.first(), Some(b'-' | b'+')));
        let (mut has_point, mut has_power) = (false, false);
        while let Some(byte) = bytes.get(end) {
            match byte {
                b'0'..=b'9' => {}
                b'.' if !has_point && !has_power => has_point = true,
                b'e' | b'E' if !has_power => {
                    has_power = true;
                    if matches!(bytes.get(end + 1), Some(b'-' | b'+')) {
                        end += 1;
                    }
                }
                _ => break,
            }
            end += 1;
        }
        let value = self.rest[..end].parse::<f64>().ok()?;
        self.rest = &self.rest[end..];
        value.is_finite().then_some(value)
    }

    /// Флаг дуги — одна цифра, следующая может стоять вплотную.
    fn flag(&mut self) -> Option<bool> {
        self.skip();
        let own = self
            .rest
            .chars()
            .next()
            .filter(|own| matches!(own, '0' | '1'))?;
        self.rest = &self.rest[1..];
        Some(own == '1')
    }
}

/// Разбирает `svg:d`. Повреждённый конец отбрасывается.
pub(crate) fn path(text: &str) -> Vec<Segment> {
    let mut output = Vec::new();
    let mut numbers = Numbers { rest: text };
    let mut command = None;
    let (mut at, mut start) = ((0.0, 0.0), (0.0, 0.0));
    // Вторая управляющая точка прошлой кривой и её вид.
    let mut last: Option<((f64, f64), char)> = None;
    while output.len() < MAX_POINTS {
        match numbers.command() {
            Some(own) => command = Some(own),
            None if numbers.rest.is_empty() => break,
            None => {}
        }
        let Some(own) = command else { break };
        let kind = own.to_ascii_lowercase();
        let base = if own.is_ascii_lowercase() {
            at
        } else {
            (0.0, 0.0)
        };
        let before = last
            .take()
            .filter(|(_, own)| *own == kind || kind == 's' || kind == 't');
        let step = (|| {
            let mut point = || Some((base.0 + numbers.next()?, base.1 + numbers.next()?));
            Some(match kind {
                'm' => {
                    let to = point()?;
                    start = to;
                    // Следующие точки без команды — уже линии.
                    command = Some(if own == 'm' { 'l' } else { 'L' });
                    output.push(Segment::Move(to.0, to.1));
                    to
                }
                'l' => {
                    let to = point()?;
                    output.push(Segment::Line(to.0, to.1));
                    to
                }
                'h' => {
                    let to = (base.0 + numbers.next()?, at.1);
                    output.push(Segment::Line(to.0, to.1));
                    to
                }
                'v' => {
                    let to = (at.0, base.1 + numbers.next()?);
                    output.push(Segment::Line(to.0, to.1));
                    to
                }
                'c' | 's' => {
                    let first = match kind {
                        'c' => point()?,
                        _ => mirrored(at, before.filter(|(_, own)| *own == 'c')),
                    };
                    let second = point()?;
                    let to = point()?;
                    last = Some((second, 'c'));
                    output.push(cubic(first, second, to));
                    to
                }
                'q' | 't' => {
                    let middle = match kind {
                        'q' => point()?,
                        _ => mirrored(at, before.filter(|(_, own)| *own == 'q')),
                    };
                    let to = point()?;
                    last = Some((middle, 'q'));
                    output.push(quadratic(at, middle, to));
                    to
                }
                'a' => {
                    let radii = (numbers.next()?, numbers.next()?);
                    let tilt = numbers.next()?;
                    let flags = (numbers.flag()?, numbers.flag()?);
                    let to = (base.0 + numbers.next()?, base.1 + numbers.next()?);
                    arc(at, radii, tilt, flags, to, &mut output);
                    to
                }
                'z' => {
                    output.push(Segment::Close);
                    command = None;
                    start
                }
                _ => return None,
            })
        })();
        let Some(to) = step else { break };
        at = to;
    }
    output
}

fn mirrored(at: (f64, f64), last: Option<((f64, f64), char)>) -> (f64, f64) {
    last.map_or(at, |((x, y), _)| (2.0 * at.0 - x, 2.0 * at.1 - y))
}

fn cubic(first: (f64, f64), second: (f64, f64), to: (f64, f64)) -> Segment {
    Segment::Cubic([first.0, first.1, second.0, second.1, to.0, to.1])
}

pub(super) fn quadratic(from: (f64, f64), middle: (f64, f64), to: (f64, f64)) -> Segment {
    let near = |end: (f64, f64)| {
        (
            end.0 + (middle.0 - end.0) * 2.0 / 3.0,
            end.1 + (middle.1 - end.1) * 2.0 / 3.0,
        )
    };
    cubic(near(from), near(to), to)
}

/// Дуга эллипса с осями вдоль координат: от угла `start` на угол `sweep`, оба
/// в радианах, по часовой стрелке. Ничего не пишет о первой точке.
pub(super) fn sweep(
    (cx, cy): (f64, f64),
    (rx, ry): (f64, f64),
    start: f64,
    sweep: f64,
    output: &mut Vec<Segment>,
) {
    let count = (sweep.abs() / std::f64::consts::FRAC_PI_2)
        .ceil()
        .clamp(1.0, 8.0);
    let step = sweep / count;
    let pull = 4.0 / 3.0 * (step / 4.0).tan();
    for index in 0..count as usize {
        let from = start + step * index as f64;
        let to = from + step;
        let place = |angle: f64, shift: f64| {
            (
                cx + rx * (angle.cos() - shift * angle.sin()),
                cy + ry * (angle.sin() + shift * angle.cos()),
            )
        };
        output.push(cubic(place(from, pull), place(to, -pull), place(to, 0.0)));
    }
}

/// Дуга SVG между двумя точками, как в приложении F к стандарту SVG.
fn arc(
    from: (f64, f64),
    (rx, ry): (f64, f64),
    tilt: f64,
    (is_large, is_clockwise): (bool, bool),
    to: (f64, f64),
    output: &mut Vec<Segment>,
) {
    let (mut rx, mut ry) = (rx.abs(), ry.abs());
    if rx == 0.0 || ry == 0.0 || from == to {
        output.push(Segment::Line(to.0, to.1));
        return;
    }
    let (sin, cos) = tilt.to_radians().sin_cos();
    let half = ((from.0 - to.0) / 2.0, (from.1 - to.1) / 2.0);
    let x = cos * half.0 + sin * half.1;
    let y = -sin * half.0 + cos * half.1;
    let reach = (x / rx).powi(2) + (y / ry).powi(2);
    if reach > 1.0 {
        rx *= reach.sqrt();
        ry *= reach.sqrt();
    }
    let below = (rx * y).powi(2) + (ry * x).powi(2);
    let share = (((rx * ry).powi(2) - below) / below).max(0.0).sqrt();
    let share = if is_large == is_clockwise {
        -share
    } else {
        share
    };
    let (cx, cy) = (share * rx * y / ry, -share * ry * x / rx);
    let start = ((y - cy) / ry).atan2((x - cx) / rx);
    let end = ((-y - cy) / ry).atan2((-x - cx) / rx);
    let mut angle = end - start;
    if is_clockwise && angle < 0.0 {
        angle += std::f64::consts::TAU;
    } else if !is_clockwise && angle > 0.0 {
        angle -= std::f64::consts::TAU;
    }
    let mut flat = Vec::new();
    sweep((cx, cy), (rx, ry), start, angle, &mut flat);
    let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
    let place = |x: f64, y: f64| (cos * x - sin * y + middle.0, sin * x + cos * y + middle.1);
    for segment in flat {
        if let Segment::Cubic([a, b, c, d, x, y]) = segment {
            output.push(cubic(place(a, b), place(c, d), place(x, y)));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_read() {
        let own = path("m10 20h5v-5l1-1 2 .5zM0,0Q3 3 6 0");
        assert_eq!(own[0], Segment::Move(10.0, 20.0));
        assert_eq!(own[1], Segment::Line(15.0, 20.0));
        assert_eq!(own[2], Segment::Line(15.0, 15.0));
        assert_eq!(own[4], Segment::Line(18.0, 14.5));
        assert_eq!(own[5], Segment::Close);
        assert_eq!(own[7], Segment::Cubic([2.0, 2.0, 4.0, 2.0, 6.0, 0.0]));
        assert!(path("m1").is_empty() && path("x 1 2").is_empty());
    }

    #[test]
    fn an_arc_ends_at_its_point() {
        let own = path("M0 0A5 5 0 01 10 0");
        let Some(Segment::Cubic([.., x, y])) = own.last() else {
            panic!("ожидалась кривая");
        };
        assert!((x - 10.0).abs() < 1e-9 && y.abs() < 1e-9);
        assert_eq!(own.len(), 3);
    }
}
