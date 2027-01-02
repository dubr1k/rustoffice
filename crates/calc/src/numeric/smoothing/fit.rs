//! Начальное состояние и подбор коэффициентов аддитивной модели.
//! Сетка и условия выбора восстановлены по пересчётам FORECAST.ETS.STAT
//! в Excel для Mac. Это приближение, особенно для коротких рядов.

use std::borrow::Cow;

use super::Smoothing;
use crate::numeric::sum;

// Сначала обычный линейный прогноз. Порядок важен для ряда без ошибок.
const LINEAR: &[[f64; 3]] = &[
    [0.9, 0.001, 0.0],
    [0.002, 0.001, 0.0],
    [0.1, 0.001, 0.0],
    [0.1, 0.099, 0.0],
    [0.126, 0.001, 0.0],
    [0.126, 0.125, 0.0],
    [0.25, 0.001, 0.0],
    [0.25, 0.125, 0.0],
    [0.25, 0.249, 0.0],
    [0.333333, 0.166667, 0.0],
    [0.5, 0.001, 0.0],
    [0.5, 0.25, 0.0],
    [0.5, 0.499, 0.0],
    [0.666667, 0.166667, 0.0],
    [0.666667, 0.5, 0.0],
    [0.75, 0.001, 0.0],
    [0.75, 0.749, 0.0],
    [0.874, 0.125, 0.0],
    [0.874, 0.749, 0.0],
    [0.9, 0.899, 0.0],
    [0.998, 0.099, 0.0],
    [0.998, 0.249, 0.0],
    [0.998, 0.499, 0.0],
    [0.998, 0.749, 0.0],
    [0.998, 0.899, 0.0],
];

// Для тройки долей (x, y, z) рассматриваем перестановки и берём
// (x + y, x, z). Доли и их суммы округлены до шести знаков.
const SEASONAL: &[[f64; 3]] = &[
    [0.751, 0.001, 0.001],
    [0.002, 0.001, 0.125],
    [0.002, 0.001, 0.25],
    [0.002, 0.001, 0.5],
    [0.002, 0.001, 0.75],
    [0.1, 0.001, 0.899],
    [0.1, 0.099, 0.899],
    [0.126, 0.001, 0.001],
    [0.126, 0.125, 0.001],
    [0.166667, 0.0833333, 0.0833333],
    [0.25, 0.001, 0.749],
    [0.25, 0.249, 0.749],
    [0.251, 0.001, 0.001],
    [0.251, 0.001, 0.25],
    [0.251, 0.25, 0.001],
    [0.251, 0.25, 0.25],
    [0.333333, 0.166667, 0.166667],
    [0.333333, 0.166667, 0.5],
    [0.5, 0.001, 0.499],
    [0.5, 0.25, 0.001],
    [0.5, 0.25, 0.25],
    [0.5, 0.499, 0.499],
    [0.501, 0.001, 0.001],
    [0.501, 0.5, 0.001],
    [0.666667, 0.166667, 0.166667],
    [0.666667, 0.5, 0.166667],
    [0.75, 0.001, 0.249],
    [0.75, 0.749, 0.249],
    [0.751, 0.75, 0.001],
    [0.9, 0.001, 0.099],
    [0.9, 0.899, 0.099],
    [0.998, 0.099, 0.001],
    [0.998, 0.249, 0.001],
    [0.998, 0.499, 0.001],
    [0.998, 0.749, 0.001],
    [0.998, 0.899, 0.001],
];

/// Наклон прямой по равноотстоящим наблюдениям. Вычитаем первое значение,
/// чтобы постоянное смещение ряда не влияло на точность наклона.
fn slope(n: usize, value: impl Fn(usize) -> f64) -> f64 {
    if n < 2 {
        return 0.0;
    }
    let count = n as f64;
    let middle = (count - 1.0) / 2.0;
    let first = value(0);
    let cross = sum((0..n).map(|i| (i as f64 - middle) * (value(i) - first)));
    cross * 12.0 / (count * (count * count - 1.0))
}

fn extended(y: &[f64], period: usize) -> Cow<'_, [f64]> {
    let len = (7 * period).div_ceil(2).max(7);
    if y.len() >= len {
        return Cow::Borrowed(y);
    }
    let drift = sum((0..period).map(|phase| {
        let n = (y.len() - phase).div_ceil(period);
        slope(n, |i| y[phase + i * period])
    })) / period as f64;
    let mut padded = y.to_vec();
    padded.extend((y.len()..len).map(|i| y[i % period] + (i / period) as f64 * drift));
    Cow::Owned(padded)
}

fn phases(y: &[f64], period: usize) -> Vec<f64> {
    let mut offsets = vec![0.0; period];
    if period == 1 {
        return offsets;
    }
    let mut counts = vec![0; period];
    let span = 2 * period;
    let mut window = sum(y[..span].iter().copied());
    for i in 0..(3 * period).min(y.len() - span) {
        let at = i + period / 2 - 1;
        offsets[at % period] += y[at] - window / span as f64;
        counts[at % period] += 1;
        window += y[i + span] - y[i];
    }
    for (offset, count) in offsets.iter_mut().zip(counts) {
        *offset /= f64::from(count);
    }
    offsets
}

/// На последних наблюдениях проверяем прогноз без обновления модели.
pub(super) fn training_len(n: usize, period: usize) -> usize {
    if n <= 10 {
        return n;
    }
    let holdout = 10.max(2 * period).max(n.div_ceil(5));
    n - holdout.min(2 * n / 5)
}

#[derive(Clone)]
struct State {
    level: f64,
    trend: f64,
    offsets: Vec<f64>,
}

impl State {
    fn step(&mut self, i: usize, observed: f64, [a, b, g]: [f64; 3], update: bool) -> f64 {
        let phase = i % self.offsets.len();
        self.level += self.trend;
        let error = observed - (self.level + self.offsets[phase]);
        if update {
            self.level += a * error;
            self.trend += b * error;
            self.offsets[phase] += g * error;
        }
        error
    }

    fn cost(&self, y: &[f64], weights: [f64; 3]) -> f64 {
        let mut state = self.clone();
        let k = training_len(y.len(), self.offsets.len());
        y.iter()
            .enumerate()
            .skip(1)
            .map(|(i, &v)| state.step(i, v, weights, i < k).powi(2))
            .sum()
    }
}

pub(super) fn fit(series: &[f64], period: usize) -> Smoothing {
    // Без двух полных циклов нельзя оценить наклон между одинаковыми фазами.
    let period = if (2..=series.len() / 2).contains(&period) {
        period
    } else {
        1
    };
    let padded = extended(series, period);
    let offsets = phases(&padded, period);
    let trend = slope(padded.len(), |i| padded[i] - offsets[i % period]);
    let mut state = State {
        level: series[0] - offsets[0],
        trend,
        offsets,
    };
    let grid = if period == 1 { LINEAR } else { SEASONAL };
    let (_, weights) = grid
        .iter()
        .map(|&weights| (state.cost(&padded, weights), weights))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .unwrap_or((0.0, grid[0]));

    // Для статистики и интервалов повторно проходим весь настоящий ряд.
    let mut errors = Vec::with_capacity(series.len());
    errors.push(0.0);
    let mut total_trend = trend;
    for (i, &value) in series.iter().enumerate().skip(1) {
        errors.push(state.step(i, value, weights, true));
        total_trend += state.trend;
    }
    let [alpha, mut beta, gamma] = weights;
    // Ограничение разворота и роста тренда приблизительное.
    let average = total_trend / series.len() as f64;
    if state.trend * average < 0.0 || state.trend.abs() > 3.2 * average.abs() {
        let last = series.len() - 1;
        state.level = series[last] - state.offsets[last % period];
        state.trend = trend;
        beta = 0.001;
    }
    Smoothing {
        alpha,
        beta,
        gamma: if period == 1 { f64::EPSILON } else { gamma },
        level: state.level,
        trend: state.trend,
        seasonal: state.offsets,
        errors,
    }
}
