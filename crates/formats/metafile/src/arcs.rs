//! Контуры прямоугольников, эллипсов и дуг в единицах рисунка.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::drawing::Step;

/// Прямоугольник по двум углам.
pub(crate) fn rectangle([from, to]: [[f64; 2]; 2]) -> Vec<Step> {
    vec![
        Step::Move(from),
        Step::Line([to[0], from[1]]),
        Step::Line(to),
        Step::Line([from[0], to[1]]),
        Step::Close,
    ]
}

/// Чем закончить дугу.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Closing {
    Open,
    Chord,
    Pie,
}

struct Oval {
    center: [f64; 2],
    radius: [f64; 2],
}

impl Oval {
    fn of([from, to]: [[f64; 2]; 2]) -> Self {
        Self {
            center: [(from[0] + to[0]) / 2.0, (from[1] + to[1]) / 2.0],
            radius: [(to[0] - from[0]).abs() / 2.0, (to[1] - from[1]).abs() / 2.0],
        }
    }

    fn at(&self, angle: f64) -> [f64; 2] {
        let (sin, cos) = angle.sin_cos();
        [
            self.center[0] + self.radius[0] * cos,
            self.center[1] + self.radius[1] * sin,
        ]
    }

    /// Угол луча из середины через точку с учётом сжатия эллипса.
    fn angle(&self, point: [f64; 2]) -> f64 {
        let x = (point[0] - self.center[0]) / self.radius[0].max(f64::MIN_POSITIVE);
        let y = (point[1] - self.center[1]) / self.radius[1].max(f64::MIN_POSITIVE);
        y.atan2(x)
    }

    /// Кривые от угла `from` на `sweep`, без начальной точки.
    fn curves(&self, from: f64, sweep: f64) -> Vec<Step> {
        let count = (sweep.abs() / FRAC_PI_2).ceil().clamp(1.0, 8.0);
        let step = sweep / count;
        let reach = 4.0 / 3.0 * (step / 4.0).tan();
        let mut output = Vec::new();
        let mut angle = from;
        for _ in 0..count as usize {
            let next = angle + step;
            let tangent = |angle: f64, side: f64| {
                let (sin, cos) = angle.sin_cos();
                let at = self.at(angle);
                [
                    at[0] - side * reach * self.radius[0] * sin,
                    at[1] + side * reach * self.radius[1] * cos,
                ]
            };
            output.push(Step::Curve(
                tangent(angle, 1.0),
                tangent(next, -1.0),
                self.at(next),
            ));
            angle = next;
        }
        output
    }
}

pub(crate) fn ellipse(area: [[f64; 2]; 2]) -> Vec<Step> {
    let oval = Oval::of(area);
    let mut output = vec![Step::Move(oval.at(0.0))];
    output.extend(oval.curves(0.0, TAU));
    output.push(Step::Close);
    output
}

/// Дуга между лучами. `is_reversed` — в сторону роста углов, то есть по часовой
/// стрелке при оси Y вниз.
pub(crate) fn arc(
    area: [[f64; 2]; 2],
    [from, to]: [[f64; 2]; 2],
    is_reversed: bool,
    closing: Closing,
) -> Vec<Step> {
    let oval = Oval::of(area);
    let (start, end) = (oval.angle(from), oval.angle(to));
    let mut sweep = match is_reversed {
        true => (end - start).rem_euclid(TAU),
        false => -(start - end).rem_euclid(TAU),
    };
    if sweep.abs() < 1e-9 {
        sweep = if is_reversed { TAU } else { -TAU };
    }
    finish(&oval, start, sweep, closing)
}

/// Дуга по углам в градусах против часовой стрелки.
pub(crate) fn angle_arc(center: [f64; 2], radius: f64, start: f64, sweep: f64) -> Vec<Step> {
    let oval = Oval {
        center,
        radius: [radius.abs(); 2],
    };
    let sweep = -sweep.to_radians().clamp(-TAU, TAU);
    finish(&oval, -start.to_radians(), sweep, Closing::Open)
}

fn finish(oval: &Oval, start: f64, sweep: f64, closing: Closing) -> Vec<Step> {
    let mut output = vec![Step::Move(oval.at(start))];
    output.extend(oval.curves(start, sweep));
    match closing {
        Closing::Open => {}
        Closing::Chord => output.push(Step::Close),
        Closing::Pie => output.extend([Step::Line(oval.center), Step::Close]),
    }
    output
}

/// Прямоугольник со скруглением `corner` — ширина и высота эллипса угла.
pub(crate) fn round_rectangle([from, to]: [[f64; 2]; 2], corner: [f64; 2]) -> Vec<Step> {
    let (left, right) = (from[0].min(to[0]), from[0].max(to[0]));
    let (top, bottom) = (from[1].min(to[1]), from[1].max(to[1]));
    let x = (corner[0].abs() / 2.0).min((right - left) / 2.0);
    let y = (corner[1].abs() / 2.0).min((bottom - top) / 2.0);
    if x <= 0.0 || y <= 0.0 {
        return rectangle([[left, top], [right, bottom]]);
    }
    let centers = [
        [right - x, top + y],
        [right - x, bottom - y],
        [left + x, bottom - y],
        [left + x, top + y],
    ];
    let mut output = Vec::new();
    for (index, center) in centers.into_iter().enumerate() {
        let oval = Oval {
            center,
            radius: [x, y],
        };
        let start = (index as f64 - 1.0) * FRAC_PI_2;
        let first = oval.at(start);
        output.push(match index {
            0 => Step::Move(first),
            _ => Step::Line(first),
        });
        output.extend(oval.curves(start, FRAC_PI_2));
    }
    output.push(Step::Close);
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arc_goes_against_the_clock_by_default() {
        let area = [[0.0, 0.0], [10.0, 10.0]];
        let rays = [[10.0, 5.0], [5.0, 0.0]];
        let last = |steps: Vec<Step>| match steps.last() {
            Some(Step::Curve(_, _, to)) => (steps.len(), to[0].round(), to[1].round()),
            _ => (0, 0.0, 0.0),
        };
        assert_eq!(last(arc(area, rays, false, Closing::Open)), (2, 5.0, 0.0));
        assert_eq!(last(arc(area, rays, true, Closing::Open)), (4, 5.0, 0.0));
    }
}
