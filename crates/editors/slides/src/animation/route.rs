//! Путь движения: `M 0 0 L 0.25 0.1 C … Z E`. Координаты — доли слайда, начало
//! отсчёта — середина фигуры.

use std::fmt::Write as _;

/// Отрезков в одной кривой.
const PARTS: usize = 24;
/// Точек в пути. Запись приходит из чужого файла.
const LIMIT: usize = 20_000;

/// Точка пути в долях слайда.
pub type Spot = (f64, f64);

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Leg {
    Move(Spot),
    Line(Spot),
    /// Две направляющие точки и конец кривой.
    Curve(Spot, Spot, Spot),
    /// Возвращает к началу.
    Close,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Route {
    pub legs: Vec<Leg>,
}

impl Route {
    /// Разбирает запись пути. Непонятный хвост отбрасывается.
    pub fn parse(text: &str) -> Self {
        let mut words = words(text).into_iter().peekable();
        let mut legs: Vec<Leg> = Vec::new();
        let (mut start, mut last) = ((0.0, 0.0), (0.0, 0.0));
        let mut command = 'L';
        let mut points = 0;
        while let Some(word) = words.next() {
            let first = match word {
                Word::Letter(letter) => {
                    command = letter;
                    match letter.to_ascii_uppercase() {
                        'Z' => {
                            legs.push(Leg::Close);
                            last = start;
                        }
                        'E' => break,
                        _ => {}
                    }
                    continue;
                }
                Word::Number(number) => number,
            };
            let mut next = || match words.peek() {
                Some(Word::Number(number)) => {
                    let number = *number;
                    words.next();
                    Some(number)
                }
                _ => None,
            };
            let base = match command.is_ascii_lowercase() {
                true => last,
                false => (0.0, 0.0),
            };
            let Some(second) = next() else { break };
            let point = |x: f64, y: f64| (base.0 + x, base.1 + y);
            let to = point(first, second);
            last = to;
            match command.to_ascii_uppercase() {
                'M' => {
                    start = to;
                    legs.push(Leg::Move(to));
                    command = if command == 'm' { 'l' } else { 'L' };
                }
                'C' => {
                    let rest: Option<Vec<f64>> = (0..4).map(|_| next()).collect();
                    let Some(rest) = rest else { break };
                    last = point(rest[2], rest[3]);
                    legs.push(Leg::Curve(to, point(rest[0], rest[1]), last));
                    points += PARTS;
                }
                _ => legs.push(Leg::Line(to)),
            }
            points += 1;
            if points > LIMIT {
                break;
            }
        }
        Self { legs }
    }

    /// Путь через точки, начиная с середины фигуры. Плавный проходит через них
    /// кривыми. `None` — точек нет или в них не числа.
    pub fn through(points: &[Spot], is_smooth: bool) -> Option<Self> {
        let mut all: Vec<Spot> = vec![(0.0, 0.0)];
        for point in points.iter().take(LIMIT / PARTS) {
            if !point.0.is_finite() || !point.1.is_finite() {
                return None;
            }
            if all.last() != Some(point) {
                all.push(*point);
            }
        }
        if all.len() < 2 {
            return None;
        }
        let mut legs = vec![Leg::Move(all[0])];
        for (at, pair) in all.windows(2).enumerate() {
            let (from, to) = (pair[0], pair[1]);
            if !is_smooth {
                legs.push(Leg::Line(to));
                continue;
            }
            // Сплайн Кэтмулла — Рома: направление в точке задают её соседи.
            let before = at.checked_sub(1).map_or(from, |at| all[at]);
            let after = all.get(at + 2).copied().unwrap_or(to);
            let near = |point: Spot, a: Spot, b: Spot| {
                (point.0 + (b.0 - a.0) / 6.0, point.1 + (b.1 - a.1) / 6.0)
            };
            legs.push(Leg::Curve(
                near(from, before, to),
                near(to, after, from),
                to,
            ));
        }
        Some(Self { legs })
    }

    /// Запись для файла.
    pub fn text(&self) -> String {
        let mut output = String::new();
        let mut write = |letter: char, points: &[Spot]| {
            if !output.is_empty() {
                output.push(' ');
            }
            output.push(letter);
            for (x, y) in points {
                let _ = write!(output, " {} {}", short(*x), short(*y));
            }
        };
        for leg in &self.legs {
            match leg {
                Leg::Move(to) => write('M', &[*to]),
                Leg::Line(to) => write('L', &[*to]),
                Leg::Curve(a, b, to) => write('C', &[*a, *b, *to]),
                Leg::Close => write('Z', &[]),
            }
        }
        write('E', &[]);
        output
    }

    /// Ломаная, по которой идёт фигура.
    pub fn points(&self) -> Vec<Spot> {
        let mut output: Vec<Spot> = Vec::new();
        let mut start = (0.0, 0.0);
        for leg in &self.legs {
            match leg {
                Leg::Move(to) => {
                    start = *to;
                    output.push(*to);
                }
                Leg::Line(to) => output.push(*to),
                Leg::Close => output.push(start),
                Leg::Curve(a, b, to) => {
                    let from = output.last().copied().unwrap_or((0.0, 0.0));
                    for step in 1..=PARTS {
                        let t = step as f64 / PARTS as f64;
                        let free = 1.0 - t;
                        let mix = |from: f64, a: f64, b: f64, to: f64| {
                            from * free.powi(3)
                                + a * 3.0 * free * free * t
                                + b * 3.0 * free * t * t
                                + to * t.powi(3)
                        };
                        output.push((mix(from.0, a.0, b.0, to.0), mix(from.1, a.1, b.1, to.1)));
                    }
                }
            }
        }
        output
    }

    /// Точка пути на доле `share` его длины.
    pub fn at(&self, share: f64) -> Spot {
        let points = self.points();
        let Some(first) = points.first().copied() else {
            return (0.0, 0.0);
        };
        let length = |a: Spot, b: Spot| (b.0 - a.0).hypot(b.1 - a.1);
        let whole: f64 = points.windows(2).map(|pair| length(pair[0], pair[1])).sum();
        let mut left = whole * share.clamp(0.0, 1.0);
        for pair in points.windows(2) {
            let own = length(pair[0], pair[1]);
            if left <= own && own > 0.0 {
                let part = left / own;
                let mix = |a: f64, b: f64| a + (b - a) * part;
                return (mix(pair[0].0, pair[1].0), mix(pair[0].1, pair[1].1));
            }
            left -= own;
        }
        points.last().copied().unwrap_or(first)
    }

    /// Узлы пути: начало и конец каждого отрезка.
    pub fn knots(&self) -> Vec<Spot> {
        self.legs.iter().filter_map(end).collect()
    }

    /// Путь, узел которого переставлен. Соседние кривые сохраняют направление.
    pub fn moved(&self, knot: usize, to: Spot) -> Self {
        let mut legs = self.legs.clone();
        let places = legs.iter().enumerate();
        let places = places.filter_map(|(at, leg)| end(leg).map(|end| (at, end)));
        let places: Vec<(usize, Spot)> = places.collect();
        let Some((at, from)) = places.get(knot).copied() else {
            return self.clone();
        };
        let by = (to.0 - from.0, to.1 - from.1);
        shift(&mut legs, at, by);
        // Замкнутый путь остаётся замкнутым.
        if let Some((last, spot)) = places.last().copied()
            && knot == 0
            && last != at
            && spot == from
        {
            shift(&mut legs, last, by);
        }
        Self { legs }
    }
}

fn end(leg: &Leg) -> Option<Spot> {
    match leg {
        Leg::Move(to) | Leg::Line(to) | Leg::Curve(_, _, to) => Some(*to),
        Leg::Close => None,
    }
}

/// Сдвигает конец отрезка вместе с ближними направляющими точками.
fn shift(legs: &mut [Leg], at: usize, by: Spot) {
    let push = |spot: &mut Spot| {
        spot.0 += by.0;
        spot.1 += by.1;
    };
    match &mut legs[at] {
        Leg::Move(to) | Leg::Line(to) => push(to),
        Leg::Curve(_, near, to) => {
            push(near);
            push(to);
        }
        Leg::Close => {}
    }
    if let Some(Leg::Curve(near, ..)) = legs.get_mut(at + 1) {
        push(near);
    }
}

/// Число без лишних знаков: точности в миллионную слайда хватает.
fn short(value: f64) -> f64 {
    let rounded = (value * 1e6).round() / 1e6;
    // Минус перед нулём в записи не нужен.
    if rounded == 0.0 { 0.0 } else { rounded }
}

enum Word {
    Letter(char),
    Number(f64),
}

fn words(text: &str) -> Vec<Word> {
    let mut output = Vec::new();
    let mut number = String::new();
    let flush = |number: &mut String, output: &mut Vec<Word>| {
        if let Ok(value) = number.parse::<f64>() {
            output.push(Word::Number(value));
        }
        number.clear();
    };
    for letter in text.chars() {
        let is_exponent = matches!(letter, 'e' | 'E')
            && number.ends_with(|c: char| c.is_ascii_digit() || c == '.');
        let after_exponent = number.ends_with(['e', 'E']);
        match letter {
            '0'..='9' | '.' => number.push(letter),
            '-' | '+' if after_exponent => number.push(letter),
            '-' | '+' => {
                flush(&mut number, &mut output);
                number.push(letter);
            }
            _ if is_exponent => number.push(letter),
            _ => {
                flush(&mut number, &mut output);
                if letter.is_ascii_alphabetic() {
                    output.push(Word::Letter(letter));
                }
            }
        }
    }
    // Хвост вроде `0E` — это число и конец пути.
    let tail = number.trim_end_matches(['e', 'E']).to_owned();
    let mut tail = tail;
    flush(&mut tail, &mut output);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str, share: f64) -> Spot {
        Route::parse(text).at(share)
    }

    fn near(a: (f64, f64), b: (f64, f64)) -> bool {
        (a.0 - b.0).abs() < 1e-3 && (a.1 - b.1).abs() < 1e-3
    }

    #[test]
    fn point_moves_evenly_along_the_path() {
        let path = "M 0 0 L 0.2 0 L 0.2 -0.1 E";
        assert!(near(at(path, 0.0), (0.0, 0.0)));
        assert!(near(at(path, 0.5), (0.15, 0.0)));
        assert!(near(at(path, 1.0), (0.2, -0.1)));
        assert!(near(at("m 0 0 l .1 0 .1 0 z", 0.5), (0.2, 0.0)));
        // Показатель степени и буква конца пути не путаются.
        let odd = "M -2.77556E-17 -3.7037E-7 L 1e-1 0E";
        assert!(near(at(odd, 1.0), (0.1, 0.0)));
        let curve = "M 0 0 C 0 0.1 0.2 0.1 0.2 0";
        assert!(near(at(curve, 0.5), (0.1, 0.075)));
        assert_eq!(at("чужая запись", 0.5), (0.0, 0.0));
    }

    #[test]
    fn route_is_written_and_reshaped() {
        let route = Route::parse("M 0 0 C 0.1 0 0.2 0.1 0.2 0.2 L 0.3 0.2 E");
        assert_eq!(Route::parse(&route.text()), route);
        let moved = route.moved(1, (0.2, 0.3));
        assert_eq!(moved.knots(), [(0.0, 0.0), (0.2, 0.3), (0.3, 0.2)]);
        let Leg::Curve(first, second, _) = moved.legs[1] else {
            panic!("кривая осталась кривой");
        };
        assert!(near(first, (0.1, 0.0)) && near(second, (0.2, 0.2)));
        let smooth = Route::through(&[(0.1, 0.0), (0.1, 0.1)], true);
        assert_eq!(smooth.map(|route| route.knots().len()), Some(3));
        assert_eq!(Route::through(&[(0.0, 0.0)], false), None);
        assert_eq!(Route::through(&[(f64::NAN, 0.0)], false), None);
    }
}
