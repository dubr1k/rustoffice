//! Экспоненциальное сглаживание с аддитивными трендом и сезонностью.

mod fit;

fn rms(errors: &[f64]) -> f64 {
    (errors.iter().map(|e| e * e).sum::<f64>() / errors.len() as f64).sqrt()
}

/// Подобранная модель и её состояние после последнего наблюдения.
#[derive(Debug, Clone)]
pub struct Smoothing {
    pub alpha: f64,
    pub beta: f64,
    pub gamma: f64,
    level: f64,
    trend: f64,
    seasonal: Vec<f64>,
    errors: Vec<f64>,
}

impl Smoothing {
    /// `season` равен единице, если сезонности нет.
    pub fn fit(series: &[f64], season: usize) -> Self {
        if series.is_empty() {
            return fit::fit(&[f64::NAN], 1);
        }
        fit::fit(series, season)
    }

    fn validation(&self) -> &[f64] {
        let n = self.errors.len();
        let start = fit::training_len(n, self.seasonal.len());
        if start == n {
            &self.errors
        } else {
            &self.errors[start..]
        }
    }

    /// Прогноз на целое число шагов вперёд.
    pub fn forecast(&self, steps: usize) -> f64 {
        let season = self.seasonal.len();
        let index = ((self.errors.len() - 1) % season + steps % season) % season;
        self.level + self.trend * steps as f64 + self.seasonal[index]
    }

    /// Стандартное отклонение прогноза на `steps` шагов.
    pub fn deviation(&self, steps: usize) -> f64 {
        let season = self.seasonal.len();
        let spread: f64 = (1..steps)
            .map(|j| {
                let repeats = season > 1 && j.is_multiple_of(season);
                let weight =
                    self.alpha + j as f64 * self.beta + if repeats { self.gamma } else { 0.0 };
                weight * weight
            })
            .sum();
        rms(&self.errors) * (1.0 + spread).sqrt()
    }

    pub fn root_mean_square(&self) -> f64 {
        rms(self.validation())
    }

    pub fn mean_absolute(&self) -> f64 {
        let errors = self.validation();
        errors.iter().map(|e| e.abs()).sum::<f64>() / errors.len() as f64
    }

    /// Средняя абсолютная ошибка относительно наивного прогноза.
    pub fn scaled(&self, series: &[f64]) -> f64 {
        if series.len() != self.errors.len() {
            return f64::NAN;
        }
        let n = fit::training_len(series.len(), self.seasonal.len());
        let naive: f64 = series[..n]
            .windows(2)
            .map(|pair| (pair[1] - pair[0]).abs())
            .sum();
        if naive == 0.0 {
            0.0
        } else {
            self.mean_absolute() / (naive / (n as f64 - 1.0))
        }
    }

    /// Симметричная средняя ошибка в долях.
    pub fn symmetric(&self, series: &[f64]) -> f64 {
        if series.len() != self.errors.len() {
            return f64::NAN;
        }
        let errors = self.validation();
        let total: f64 = series[series.len() - errors.len()..]
            .iter()
            .zip(errors)
            .map(|(value, error)| {
                let scale = (value.abs() + (value - error).abs()) / 2.0;
                if scale == 0.0 {
                    0.0
                } else {
                    error.abs() / scale
                }
            })
            .sum();
        total / errors.len() as f64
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
    fn invalid_samples_do_not_panic() {
        assert!(Smoothing::fit(&[], 1).forecast(1).is_nan());
        let model = Smoothing::fit(&[1., 2.], 1);
        assert!(model.symmetric(&[]).is_nan());
        assert!(model.scaled(&[1.]).is_nan());
        assert!(model.forecast(usize::MAX).is_finite());
    }

    #[test]
    fn excel_forecasts_and_validation_errors() {
        let series = [
            913.36, 902.85, 982.2, 886.31, 874.44, 862.96, 851.81, 740.29, 679.08, 684.1, 680.54,
            661.64,
        ];
        let model = Smoothing::fit(&series, 1);
        assert_eq!((model.alpha, model.beta), (0.75, 0.001));
        assert!((model.forecast(2) - 599.281_046_415_751_6).abs() < 1e-10);
        assert!((model.mean_absolute() - 30.290_085_443_292_867).abs() < 1e-10);
        assert!((model.root_mean_square() - 33.010_952_049_956_06).abs() < 1e-10);
        assert!((model.scaled(&series) - 0.639_089_122_292_702_8).abs() < 1e-10);
        assert!((model.symmetric(&series) - 0.044_477_459_771_771_616).abs() < 1e-10);
        let z = 1.959_963_984_540_054;
        assert!((z * model.deviation(3) - 132.710_519_468_194_3).abs() < 1e-9);
    }

    #[test]
    fn excel_seasonal_forecast_crosses_the_period() {
        let series = [
            57.01, 48.32, 53.26, 60.22, 58.19, 46.61, 55.09, 57.16, 58.98, 45.87, 54.13, 58.93,
        ];
        let model = Smoothing::fit(&series, 4);
        assert_eq!(
            (model.alpha, model.beta, model.gamma),
            (0.126, 0.001, 0.001)
        );
        assert!((model.forecast(1) - 57.198_439_313_041_73).abs() < 1e-10);
        assert!((model.forecast(5) - 57.081_730_759_552_54).abs() < 1e-10);
        let z = 1.959_963_984_540_054;
        assert!((z * model.deviation(5) - 2.597_858_434_354_547_4).abs() < 1e-9);
    }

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
