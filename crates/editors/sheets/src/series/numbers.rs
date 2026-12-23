//! Арифметический и геометрический ряд.

use ro_i18n::Phrase;

use crate::EditError;

/// Ряд растёт от последней ячейки образца вперёд и от первой назад.
pub(super) struct Progression {
    first: f64,
    last: f64,
    count: i64,
    step: f64,
    is_growth: bool,
}

impl Progression {
    /// Без шага строится прямая, ближайшая к числам образца.
    pub fn linear(numbers: &[f64], step: Option<f64>) -> Self {
        let (first, last, step) = match step {
            Some(step) => (numbers[0], numbers[numbers.len() - 1], step),
            None => line(numbers),
        };
        Self {
            first,
            last,
            count: numbers.len() as i64,
            step,
            is_growth: false,
        }
    }

    pub fn growth(numbers: &[f64], ratio: Option<f64>) -> Result<Self, EditError> {
        let sign = numbers[0].signum();
        let (first, last, step) = match ratio {
            Some(ratio) => (numbers[0], numbers[numbers.len() - 1], ratio),
            None => {
                let is_steady = numbers.iter().all(|n| *n != 0.0 && n.signum() == sign);
                if numbers.len() < 2 || !is_steady {
                    return Err(EditError::Series(Phrase::new(
                        "для геометрического ряда нужны два числа одного знака или шаг",
                        "a growth series needs two numbers of the same sign or a step",
                    )));
                }
                let logs: Vec<f64> = numbers.iter().map(|n| n.abs().ln()).collect();
                let (first, last, step) = line(&logs);
                (sign * first.exp(), sign * last.exp(), step.exp())
            }
        };
        Ok(Self {
            first,
            last,
            count: numbers.len() as i64,
            step,
            is_growth: true,
        })
    }

    pub fn at(&self, order: i64) -> f64 {
        let (base, steps) = match order < 0 {
            true => (self.first, order),
            false => (self.last, order - self.count + 1),
        };
        round(match self.is_growth {
            true => base * self.step.powf(steps as f64),
            false => base + self.step * steps as f64,
        })
    }
}

/// Начало, конец и наклон прямой по методу наименьших квадратов. Для чисел с
/// постоянной разностью крайние точки совпадают с самими числами.
fn line(values: &[f64]) -> (f64, f64, f64) {
    let count = values.len() as f64;
    let (first, last) = (values[0], values[values.len() - 1]);
    if values.len() < 2 {
        return (first, last, 0.0);
    }
    let step = (last - first) / (count - 1.0);
    let scale = first.abs().max(last.abs()).max(f64::MIN_POSITIVE);
    let mut expected = values.iter().enumerate();
    if expected.all(|(index, value)| (first + step * index as f64 - value).abs() <= scale * 1e-12) {
        return (first, last, step);
    }
    let middle = (count - 1.0) / 2.0;
    let mean = values.iter().sum::<f64>() / count;
    let (mut above, mut below) = (0.0, 0.0);
    for (index, value) in values.iter().enumerate() {
        let x = index as f64 - middle;
        above += x * (value - mean);
        below += x * x;
    }
    let slope = above / below;
    (mean - slope * middle, mean + slope * middle, slope)
}

/// Excel хранит пятнадцать значащих цифр, поэтому 0,1 и 0,2 дают ровно 0,3.
fn round(value: f64) -> f64 {
    format!("{value:.14e}").parse().unwrap_or(value)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn continues_both_ways_without_noise() {
        let steady = Progression::linear(&[0.1, 0.2], None);
        assert_eq!([2, 3, -1].map(|order| steady.at(order)), [0.3, 0.4, 0.0]);
        let trend = Progression::linear(&[1.0, 2.0, 4.0], None);
        assert_eq!(trend.at(3), 5.333_333_333_333_33);
        let growth = Progression::growth(&[2.0, 4.0], None).unwrap();
        assert_eq!([2, 3, -1].map(|order| growth.at(order)), [8.0, 16.0, 1.0]);
        assert!(Progression::growth(&[5.0], None).is_err());
    }
}
