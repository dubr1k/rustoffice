/// Ось с круглыми делениями.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Axis {
    pub low: f64,
    pub high: f64,
    pub step: f64,
}

impl Axis {
    /// Подбирает границы, чтобы ось содержала все значения и ноль, если он близко.
    pub fn around(values: impl Iterator<Item = f64>, from_zero: bool) -> Self {
        let (mut low, mut high) = values
            .filter(|value| value.is_finite())
            .fold((f64::INFINITY, f64::NEG_INFINITY), |(low, high), value| {
                (low.min(value), high.max(value))
            });
        if low > high {
            (low, high) = (0.0, 1.0);
        }
        if from_zero || (low > 0.0 && low < high * 0.8) {
            low = low.min(0.0);
            high = high.max(0.0);
        }
        if high - low < f64::EPSILON * high.abs().max(1.0) {
            let pad = if high == 0.0 { 1.0 } else { high.abs() * 0.5 };
            if high >= 0.0 { high += pad } else { low -= pad }
        }
        let step = nice((high - low) / 5.0);
        let top = (high / step).ceil() * step;
        Self {
            low: (low / step).floor() * step,
            // Запас сверху, чтобы столбец не упирался в край.
            high: if high > 0.0 && top - high < step * 0.05 {
                top + step
            } else {
                top
            },
            step,
        }
    }

    /// Шаг делений для границ, которые задал пользователь.
    pub fn refined(self) -> Self {
        let step = nice((self.high - self.low) / 5.0);
        let is_odd = self.step <= 0.0 || (self.high - self.low) / self.step > 12.0;
        let is_sparse = (self.high - self.low) / self.step < 2.0;
        match is_odd || is_sparse {
            true => Self { step, ..self },
            false => self,
        }
    }

    /// Положение значения на оси от нуля до единицы.
    pub fn share(&self, value: f64) -> f64 {
        (value - self.low) / (self.high - self.low)
    }

    pub fn ticks(&self) -> impl Iterator<Item = f64> {
        let (low, step) = (self.low, self.step);
        let count = ((self.high - self.low) / step).round().clamp(0.0, 50.0) as usize;
        // Произведение на целое число не накапливает погрешность. Деления
        // остаются круглыми и при некруглой нижней границе.
        let first = (low / step - 1e-9).ceil();
        (0..=count).map(move |index| (first + index as f64) * step)
    }
}

/// Ближайший сверху шаг вида 1, 2, 2,5 или 5 на степень десяти.
fn nice(raw: f64) -> f64 {
    let power = 10f64.powf(raw.log10().floor());
    let share = raw / power;
    let factor = [1.0, 2.0, 2.5, 5.0, 10.0]
        .into_iter()
        .find(|f| share <= *f * 1.000_001);
    factor.unwrap_or(10.0) * power
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticks_are_round_and_cover_values() {
        let axis = Axis::around([37.5, 12.0, 50.0].into_iter(), true);
        assert_eq!((axis.low, axis.step), (0.0, 10.0));
        assert!(axis.high > 50.0);
        assert_eq!(axis.ticks().take(3).collect::<Vec<_>>(), [0.0, 10.0, 20.0]);
        let axis = Axis::around([-0.3, 0.2].into_iter(), true);
        assert!(axis.low <= -0.3 && axis.high >= 0.2);
        assert!(axis.ticks().any(|tick| tick == 0.0));
        let empty = Axis::around(std::iter::empty(), true);
        assert!(empty.high > empty.low);
        let same = Axis::around([7.0].into_iter(), false);
        assert!(same.low < 7.0 || same.high > 7.0);
    }
}
