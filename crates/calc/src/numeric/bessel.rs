//! Функции Бесселя целого порядка через интегральные представления.

use std::f64::consts::PI;

/// Правило трапеций для периодической функции сходится экспоненциально.
fn periodic(points: usize, function: impl Fn(f64) -> f64) -> f64 {
    let step = PI / points as f64;
    let ends = 0.5 * (function(0.0) + function(PI));
    let inner = super::sum((1..points).map(|index| function(index as f64 * step)));
    (ends + inner) / points as f64
}

fn points(n: f64, x: f64) -> usize {
    (n + x.abs()) as usize * 2 + 64
}

pub fn j(n: f64, x: f64) -> f64 {
    periodic(points(n, x), |t| (n * t - x * t.sin()).cos())
}

pub fn i(n: f64, x: f64) -> f64 {
    periodic(points(n, x), |t| (x * t.cos()).exp() * (n * t).cos())
}

/// Интеграл на луче от быстро убывающей функции методом двойной экспоненты.
fn ray(function: impl Fn(f64) -> f64) -> f64 {
    let step = 1.0 / 64.0;
    super::sum((-320..=320).map(|index| {
        let s = f64::from(index) * step;
        let t = (PI / 2.0 * s.sinh()).exp();
        let weight = t * PI / 2.0 * s.cosh();
        let value = function(t) * weight;
        if value.is_finite() { value } else { 0.0 }
    })) * step
}

/// Интеграл на конечном отрезке методом двойной экспоненты.
fn segment(low: f64, high: f64, function: impl Fn(f64) -> f64) -> f64 {
    let step = 1.0 / 128.0;
    let (middle, half) = (f64::midpoint(low, high), (high - low) / 2.0);
    super::sum((-512..=512).map(|index| {
        let s = f64::from(index) * step;
        let inner = PI / 2.0 * s.sinh();
        let weight = PI / 2.0 * s.cosh() / inner.cosh().powi(2);
        let value = function(middle + half * inner.tanh()) * weight;
        if value.is_finite() { value } else { 0.0 }
    })) * step
        * half
}

pub fn k(n: f64, x: f64) -> f64 {
    ray(|t| (-x * t.cosh() + n * t).exp() * 0.5 * (1.0 + (-2.0 * n * t).exp()))
}

pub fn y(n: f64, x: f64) -> f64 {
    let sign = if n % 2.0 == 0.0 { 1.0 } else { -1.0 };
    let wave = segment(0.0, PI, |t| (x * t.sin() - n * t).sin());
    let decay = ray(|t| {
        let fall = -x * t.sinh();
        (fall + n * t).exp() + sign * (fall - n * t).exp()
    });
    (wave - decay) / PI
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_values() {
        for (value, expected) in [
            (j(2.0, 1.9), 0.329_925_727_692_387_3),
            (j(0.0, 0.0), 1.0),
            (i(1.0, 1.5), 0.981_666_428_577_907_6),
            (k(1.0, 1.5), 0.277_387_800_456_843_8),
            (y(1.0, 2.5), 0.145_918_137_966_785_8),
            (y(0.0, 1.0), 0.088_256_964_215_676_96),
            (j(3.0, 50.0), 0.092_734_804_062_218_9),
        ] {
            assert!((value - expected).abs() < 1e-11, "{value} != {expected}");
        }
    }
}
