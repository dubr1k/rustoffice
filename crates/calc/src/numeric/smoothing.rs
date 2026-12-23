//! Экспоненциальное сглаживание с аддитивными трендом и сезонностью.
//!
//! Excel не раскрывает способ подбора коэффициентов. Здесь они минимизируют
//! сумму квадратов ошибок прогноза на шаг, поэтому последние знаки могут
//! отличаться.

/// Подобранная модель и её состояние после последнего наблюдения.
#[derive(Debug, Clone)]
pub struct Smoothing {
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    level: f64,
    trend: f64,
    seasonal: Vec<f64>,
    /// Число наблюдений. Нужно, чтобы продолжить сезон с верного места.
    count: usize,
    errors: Vec<f64>,
}

impl Smoothing {
    /// `season` равен единице, если сезонности нет.
    pub fn fit(series: &[f64], season: usize) -> Self {
        let season = season.max(1);
        let cost = |weights: &[f64; 3]| {
            run(series, season, *weights)
                .errors
                .iter()
                .map(|e| e * e)
                .sum::<f64>()
        };
        let steps = [0.05, 0.2, 0.4, 0.6, 0.8, 0.95];
        let gammas: &[f64] = if season > 1 { &steps } else { &[0.0] };
        let mut best = ([0.5, 0.1, 0.0], f64::INFINITY);
        for alpha in steps {
            for beta in [0.0, 0.05, 0.2, 0.5, 0.9] {
                for gamma in gammas {
                    let weights = [alpha, beta, *gamma];
                    let value = cost(&weights);
                    if value < best.1 {
                        best = (weights, value);
                    }
                }
            }
        }
        // Покоординатный спуск с уменьшением шага.
        let mut step = 0.1;
        while step > 1e-5 {
            let mut improved = false;
            for index in 0..if season > 1 { 3 } else { 2 } {
                for direction in [-step, step] {
                    let mut weights = best.0;
                    weights[index] = (weights[index] + direction).clamp(0.0, 1.0);
                    let value = cost(&weights);
                    if value < best.1 {
                        best = (weights, value);
                        improved = true;
                    }
                }
            }
            if !improved {
                step /= 2.0;
            }
        }
        run(series, season, best.0)
    }

    /// Прогноз на целое число шагов вперёд.
    pub fn forecast(&self, steps: usize) -> f64 {
        let season = self.seasonal.len();
        let index = (self.count + steps - 1) % season;
        self.level + self.trend * steps as f64 + self.seasonal[index]
    }

    /// Стандартное отклонение прогноза на `steps` шагов.
    pub fn deviation(&self, steps: usize) -> f64 {
        let season = self.seasonal.len();
        let spread: f64 = (1..steps)
            .map(|j| {
                let repeats = season > 1 && j.is_multiple_of(season);
                let weight = self.alpha * (1.0 + j as f64 * self.beta)
                    + if repeats {
                        self.gamma * (1.0 - self.alpha)
                    } else {
                        0.0
                    };
                weight * weight
            })
            .sum();
        self.root_mean_square() * (1.0 + spread).sqrt()
    }

    pub fn root_mean_square(&self) -> f64 {
        (self.errors.iter().map(|e| e * e).sum::<f64>() / self.errors.len() as f64).sqrt()
    }

    pub fn mean_absolute(&self) -> f64 {
        self.errors.iter().map(|e| e.abs()).sum::<f64>() / self.errors.len() as f64
    }

    /// Средняя абсолютная ошибка относительно наивного прогноза.
    pub fn scaled(&self, series: &[f64]) -> f64 {
        let naive: f64 = series
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .sum();
        self.mean_absolute() / (naive / (series.len() as f64 - 1.0))
    }

    /// Симметричная средняя ошибка в долях.
    pub fn symmetric(&self, series: &[f64]) -> f64 {
        let total: f64 = series
            .iter()
            .zip(&self.errors)
            .map(|(value, error)| {
                let scale = (value.abs() + (value - error).abs()) / 2.0;
                if scale == 0.0 {
                    0.0
                } else {
                    error.abs() / scale
                }
            })
            .sum();
        total / series.len() as f64
    }
}

fn run(series: &[f64], season: usize, [alpha, beta, gamma]: [f64; 3]) -> Smoothing {
    let cycles = (series.len() / season).max(1);
    let mean = |from: usize, to: usize| series[from..to].iter().sum::<f64>() / (to - from) as f64;
    let trend = if season > 1 && cycles > 1 {
        (mean(season, 2 * season) - mean(0, season)) / season as f64
    } else if series.len() > 1 {
        series[1] - series[0]
    } else {
        0.0
    };
    let mut seasonal = vec![0.0; season];
    let mut level = series[0] - trend;
    if season > 1 {
        let first = mean(0, season.min(series.len()));
        let middle = (season as f64 - 1.0) / 2.0;
        level = first - trend * (middle + 1.0);
        for (index, slot) in seasonal.iter_mut().enumerate().take(series.len()) {
            *slot = series[index] - (first + trend * (index as f64 - middle));
        }
    }
    let mut trend = trend;
    let mut errors = Vec::with_capacity(series.len());
    for (index, value) in series.iter().enumerate() {
        let slot = index % season;
        let error = value - (level + trend + seasonal[slot]);
        errors.push(error);
        let next = level + trend + alpha * error;
        trend += alpha * beta * error;
        seasonal[slot] += gamma * (1.0 - alpha) * error;
        level = next;
    }
    if season == 1 {
        seasonal[0] = 0.0;
    }
    Smoothing {
        alpha,
        beta,
        gamma,
        level,
        trend,
        seasonal,
        count: series.len(),
        errors,
    }
}

/// Длина сезона по автокорреляции ряда без тренда. Единица означает её отсутствие.
pub fn detect_season(series: &[f64]) -> usize {
    let count = series.len();
    if count < 6 {
        return 1;
    }
    let middle = (count as f64 - 1.0) / 2.0;
    let mean = series.iter().sum::<f64>() / count as f64;
    let spread: f64 = (0..count).map(|i| (i as f64 - middle).powi(2)).sum();
    let slope = series
        .iter()
        .enumerate()
        .map(|(i, value)| (i as f64 - middle) * (value - mean))
        .sum::<f64>()
        / spread;
    let rest: Vec<f64> = series
        .iter()
        .enumerate()
        .map(|(i, value)| value - mean - slope * (i as f64 - middle))
        .collect();
    let total: f64 = rest.iter().map(|x| x * x).sum();
    if total <= 1e-12 * mean.abs().max(1.0) {
        return 1;
    }
    let correlation = |lag: usize| {
        let sum: f64 = rest.iter().zip(&rest[lag..]).map(|(a, b)| a * b).sum();
        // Поправка на укороченный ряд, чтобы большие сдвиги не проигрывали.
        sum / total * count as f64 / (count - lag) as f64
    };
    let limit = (count / 2).min(8760);
    let mut best = (1, 0.3);
    for lag in 2..=limit {
        let value = correlation(lag);
        if value > best.1 + 0.05 {
            best = (lag, value);
        }
    }
    best.0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_exact_patterns() {
        let line: Vec<f64> = (0..12).map(|i| 10.0 + 3.0 * f64::from(i)).collect();
        let model = Smoothing::fit(&line, 1);
        assert!((model.forecast(1) - 46.0).abs() < 1e-6);
        assert!((model.forecast(4) - 55.0).abs() < 1e-6);

        let wave = [5.0, -3.0, 1.0, -3.0];
        let seasonal: Vec<f64> = (0..24)
            .map(|i| 100.0 + f64::from(i) + wave[i as usize % 4])
            .collect();
        assert_eq!(detect_season(&seasonal), 4);
        let model = Smoothing::fit(&seasonal, 4);
        for step in 1..=6usize {
            let index = 23 + step;
            let exact = 100.0 + index as f64 + wave[index % 4];
            assert!(
                (model.forecast(step) - exact).abs() < 1e-3,
                "{step}: {}",
                model.forecast(step)
            );
        }
        assert_eq!(detect_season(&line), 1);
    }
}
