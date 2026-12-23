//! Вычисление формул и построение контура.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, PI, TAU};

use super::{Definition, Guide, Shade, Step};

/// Шестидесятитысячных долей градуса в полном обороте.
const TURN: f64 = 21_600_000.0;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Segment {
    Move(f64, f64),
    Line(f64, f64),
    Cubic([f64; 6]),
    Close,
}

/// Одна часть фигуры со своей заливкой.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Figure {
    pub segments: Vec<Segment>,
    pub shade: Shade,
    pub is_stroked: bool,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Outline {
    pub figures: Vec<Figure>,
    /// Область текста: левый, верхний, правый и нижний край.
    pub text: [f64; 4],
}

struct Values<'a> {
    known: HashMap<&'a str, f64>,
    width: f64,
    height: f64,
}

impl<'a> Values<'a> {
    fn new(
        definition: &'a Definition,
        adjust: &'a [(String, i64)],
        width: f64,
        height: f64,
    ) -> Self {
        let mut values = Self {
            known: HashMap::new(),
            width,
            height,
        };
        for guide in &definition.adjust {
            let own = adjust.iter().find(|(name, _)| *name == guide.name);
            let value = own.map_or_else(|| values.formula(guide), |(_, value)| *value as f64);
            values.known.insert(&guide.name, value);
        }
        for guide in &definition.guides {
            let value = values.formula(guide);
            values.known.insert(&guide.name, value);
        }
        values
    }

    fn get(&self, name: &str) -> f64 {
        if let Some(value) = self.known.get(name) {
            return *value;
        }
        if let Ok(value) = name.parse::<f64>() {
            return value;
        }
        let (w, h) = (self.width, self.height);
        let part = |prefix: &str, whole: f64| {
            let share = name.strip_prefix(prefix)?;
            if share.is_empty() {
                return Some(whole);
            }
            let share: f64 = share.parse().ok()?;
            Some(whole / share).filter(|value| value.is_finite())
        };
        match name {
            "l" | "t" => 0.0,
            "r" => w,
            "b" => h,
            "hc" => w / 2.0,
            "vc" => h / 2.0,
            "ls" => w.max(h),
            "ss" => w.min(h),
            "cd2" => TURN / 2.0,
            "cd4" => TURN / 4.0,
            "cd8" => TURN / 8.0,
            "3cd4" => TURN * 0.75,
            "3cd8" => TURN * 0.375,
            "5cd8" => TURN * 0.625,
            "7cd8" => TURN * 0.875,
            _ => part("ssd", w.min(h))
                .or_else(|| part("wd", w))
                .or_else(|| part("hd", h))
                .or_else(|| part("w", w))
                .or_else(|| part("h", h))
                .unwrap_or(0.0),
        }
    }

    fn formula(&self, guide: &Guide) -> f64 {
        let mut words = guide.formula.iter();
        let action = words.next().map_or("", String::as_str);
        let mut next = || words.next().map_or(0.0, |word| self.get(word));
        let (x, y, z) = (next(), next(), next());
        let angle = |value: f64| value / TURN * TAU;
        let value = match action {
            "val" => x,
            "*/" => x * y / z,
            "+-" => x + y - z,
            "+/" => (x + y) / z,
            "?:" => {
                if x > 0.0 {
                    y
                } else {
                    z
                }
            }
            "abs" => x.abs(),
            "at2" => y.atan2(x) / TAU * TURN,
            "cat2" => x * z.atan2(y).cos(),
            "sat2" => x * z.atan2(y).sin(),
            "cos" => x * angle(y).cos(),
            "sin" => x * angle(y).sin(),
            "tan" => x * angle(y).tan(),
            "max" => x.max(y),
            "min" => x.min(y),
            "mod" => (x * x + y * y + z * z).sqrt(),
            "pin" => {
                if y < x {
                    x
                } else if y > z {
                    z
                } else {
                    y
                }
            }
            "sqrt" => x.max(0.0).sqrt(),
            _ => 0.0,
        };
        // Деление на ноль у вырожденной фигуры не должно испортить весь контур.
        if value.is_finite() { value } else { 0.0 }
    }
}

/// `unit` — сколько EMU в единице, в которой заданы размеры и нужен контур.
/// Числа в самом контуре всегда в EMU.
pub(super) fn outline(
    definition: &Definition,
    adjust: &[(String, i64)],
    (width, height): (f64, f64),
    unit: f64,
) -> Outline {
    let values = Values::new(definition, adjust, width * unit, height * unit);
    let text = match &definition.text {
        Some(sides) => {
            let [left, top, right, bottom] = sides.each_ref().map(|side| values.get(side) / unit);
            // У круговых фигур область бывает вывернута.
            [
                left.min(right),
                top.min(bottom),
                left.max(right),
                top.max(bottom),
            ]
        }
        None => [0.0, 0.0, width, height],
    };
    let figures = definition.paths.iter().map(|path| {
        let scale = |own: Option<i64>, whole: f64| match own {
            Some(own) if own > 0 => (whole, own as f64),
            _ => (1.0, unit),
        };
        let mut pen = Pen {
            segments: Vec::with_capacity(path.steps.len()),
            scale: (scale(path.width, width), scale(path.height, height)),
            at: (0.0, 0.0),
            start: (0.0, 0.0),
        };
        for step in &path.steps {
            pen.step(step, &values);
        }
        Figure {
            segments: pen.segments,
            shade: path.shade,
            is_stroked: path.is_stroked,
        }
    });
    Outline {
        figures: figures.collect(),
        text,
    }
}

struct Pen {
    segments: Vec<Segment>,
    /// На что умножить и разделить координату контура по каждой оси.
    scale: ((f64, f64), (f64, f64)),
    /// Текущая точка в координатах контура.
    at: (f64, f64),
    start: (f64, f64),
}

impl Pen {
    fn place(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let side = |value: f64, (whole, own): (f64, f64)| value * whole / own;
        (side(x, self.scale.0), side(y, self.scale.1))
    }

    fn cubic(&mut self, a: (f64, f64), b: (f64, f64), end: (f64, f64)) {
        let ((ax, ay), (bx, by), (x, y)) = (self.place(a), self.place(b), self.place(end));
        self.segments.push(Segment::Cubic([ax, ay, bx, by, x, y]));
        self.at = end;
    }

    fn step(&mut self, step: &Step, values: &Values<'_>) {
        let point = |x: &String, y: &String| (values.get(x), values.get(y));
        match step {
            Step::Move([x, y]) => {
                self.at = point(x, y);
                self.start = self.at;
                let (x, y) = self.place(self.at);
                self.segments.push(Segment::Move(x, y));
            }
            Step::Line([x, y]) => {
                self.at = point(x, y);
                let (x, y) = self.place(self.at);
                self.segments.push(Segment::Line(x, y));
            }
            Step::Cubic([ax, ay, bx, by, x, y]) => {
                self.cubic(point(ax, ay), point(bx, by), point(x, y));
            }
            Step::Quadratic([cx, cy, x, y]) => {
                let (control, end, from) = (point(cx, cy), point(x, y), self.at);
                let lift = |near: (f64, f64)| {
                    (
                        near.0 + (control.0 - near.0) * 2.0 / 3.0,
                        near.1 + (control.1 - near.1) * 2.0 / 3.0,
                    )
                };
                self.cubic(lift(from), lift(end), end);
            }
            Step::Arc([width, height, start, sweep]) => {
                let radii = (values.get(width), values.get(height));
                let turn = |value: f64| value / TURN * TAU;
                self.arc(radii, turn(values.get(start)), turn(values.get(sweep)));
            }
            Step::Close => {
                self.at = self.start;
                self.segments.push(Segment::Close);
            }
        }
    }

    /// Дуга эллипса от текущей точки. Углы — видимые направления из центра.
    fn arc(&mut self, (rx, ry): (f64, f64), start: f64, sweep: f64) {
        if sweep == 0.0 || (rx == 0.0 && ry == 0.0) {
            return;
        }
        // Угол параметра отличается от видимого, если радиусы разные.
        let parameter = |angle: f64| {
            let base = (rx * angle.sin()).atan2(ry * angle.cos());
            // Разница мала, поэтому полные обороты остаются от видимого угла.
            let shift = (base - angle + PI).rem_euclid(TAU) - PI;
            angle + shift
        };
        let from = parameter(start);
        let to = match sweep.abs() >= TAU {
            true => from + TAU * sweep.signum(),
            false => {
                let end = parameter(start + sweep);
                // Направление обхода задаёт знак поворота.
                match sweep > 0.0 {
                    true if end < from => end + TAU,
                    false if end > from => end - TAU,
                    _ => end,
                }
            }
        };
        let center = (self.at.0 - rx * from.cos(), self.at.1 - ry * from.sin());
        let count = ((to - from).abs() / FRAC_PI_2 - 1e-9).ceil().max(1.0) as usize;
        let part = (to - from) / count as f64;
        let reach = 4.0 / 3.0 * (part / 4.0).tan();
        let on = |angle: f64| (center.0 + rx * angle.cos(), center.1 + ry * angle.sin());
        for index in 0..count {
            let (a, b) = (from + part * index as f64, from + part * (index + 1) as f64);
            let ((ax, ay), (bx, by)) = (on(a), on(b));
            self.cubic(
                (ax - rx * a.sin() * reach, ay + ry * a.cos() * reach),
                (bx + rx * b.sin() * reach, by - ry * b.cos() * reach),
                (bx, by),
            );
        }
    }
}

pub(super) fn handles(
    definition: &Definition,
    adjust: &[(String, i64)],
    width: f64,
    height: f64,
) -> Vec<(f64, f64)> {
    let values = Values::new(definition, adjust, width, height);
    let all = definition.handles.iter();
    all.map(|handle| (values.get(&handle.x), values.get(&handle.y)))
        .collect()
}

/// Подбирает величины так, чтобы точка оказалась ближе всего к указателю.
/// Обратных формул в стандарте нет, поэтому каждая ось ищется перебором с
/// уточнением.
pub(super) fn adjusted(
    definition: &Definition,
    adjust: &[(String, i64)],
    index: usize,
    to: (f64, f64),
    width: f64,
    height: f64,
) -> Vec<(String, i64)> {
    let Some(handle) = definition.handles.get(index) else {
        return adjust.to_vec();
    };
    let mut output: Vec<(String, i64)> = {
        let values = Values::new(definition, adjust, width, height);
        let all = definition.adjust.iter();
        all.map(|guide| (guide.name.clone(), values.get(&guide.name).round() as i64))
            .collect()
    };
    let distance = |adjust: &[(String, i64)]| {
        let found = handles(definition, adjust, width, height)[index];
        (found.0 - to.0).hypot(found.1 - to.1)
    };
    // Две оси могут зависеть друг от друга, второй проход это учитывает.
    for _ in 0..2 {
        for axis in handle.axes.iter().flatten() {
            let Some(at) = output.iter().position(|(name, _)| *name == axis.guide) else {
                continue;
            };
            let values = Values::new(definition, &output, width, height);
            let limit = |name: &str| values.get(name).clamp(-1_000_000.0, 21_600_000.0);
            let (mut low, mut high) = (limit(&axis.min), limit(&axis.max));
            if low >= high {
                continue;
            }
            let mut best = (distance(&output), output[at].1);
            for _ in 0..7 {
                let step = (high - low) / 16.0;
                for part in 0..=16 {
                    let value = (low + step * f64::from(part)).round() as i64;
                    output[at].1 = value;
                    let found = distance(&output);
                    if found < best.0 {
                        best = (found, value);
                    }
                }
                let middle = best.1 as f64;
                (low, high) = ((middle - step).max(low), (middle + step).min(high));
            }
            output[at].1 = best.1;
        }
    }
    output
}
