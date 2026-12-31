//! Центральные моменты. Нормируем каждый столбец отдельно и возвращаем
//! размерность только у результата. Так, отклонение 10^200 представимо,
//! хотя его квадрат выходит за пределы f64.

use super::{Sum, sum};

struct Axis {
    unit: f64,
    mean: f64,
    residual: f64,
}

impl Axis {
    fn new(values: impl ExactSizeIterator<Item = f64> + Clone) -> Self {
        let n = values.len() as f64;
        let largest = values.clone().map(f64::abs).fold(0., f64::max);
        // Степень двойки не округляет значащие биты близких значений.
        let unit = f64::from_bits(largest.to_bits() & (0x7ff << 52)).max(f64::MIN_POSITIVE);
        let mean = sum(values.clone().map(|x| x / unit)) / n;
        // Малая поправка потерялась бы при сложении с большим средним.
        let residual = sum(values.map(|x| x / unit - mean)) / n;
        Self {
            unit,
            mean,
            residual,
        }
    }

    fn delta(&self, x: f64) -> f64 {
        (x / self.unit - self.mean) - self.residual
    }
}

pub fn spread(values: &[f64], divisor: f64, root: bool) -> f64 {
    let axis = Axis::new(values.iter().copied());
    let variance = sum(values.iter().map(|&x| axis.delta(x).powi(2))) / divisor;
    if root {
        variance.sqrt() * axis.unit
    } else {
        variance * axis.unit * axis.unit
    }
}

pub struct Paired {
    x: Axis,
    y: Axis,
    xx: f64,
    yy: f64,
    xy: f64,
}

impl Paired {
    /// Порядок (y, x) совпадает с аргументами регрессии в таблице.
    pub fn new(pairs: &[(f64, f64)]) -> Self {
        let x = Axis::new(pairs.iter().map(|&(_, x)| x));
        let y = Axis::new(pairs.iter().map(|&(y, _)| y));
        let (mut xx, mut yy, mut xy) = (Sum::default(), Sum::default(), Sum::default());
        for &(b, a) in pairs {
            let (dx, dy) = (x.delta(a), y.delta(b));
            xx.add(dx * dx);
            yy.add(dy * dy);
            xy.add(dx * dy);
        }
        Self {
            x,
            y,
            xx: xx.value(),
            yy: yy.value(),
            xy: xy.value(),
        }
    }

    pub fn correlation(&self) -> Option<f64> {
        let scale = (self.xx * self.yy).sqrt();
        (scale != 0.).then(|| (self.xy / scale).clamp(-1., 1.))
    }

    pub fn covariance(&self, divisor: f64) -> f64 {
        let product = self.x.unit * self.y.unit;
        let value = self.xy / divisor;
        if product.is_normal() {
            value * product
        } else {
            value * self.x.unit * self.y.unit
        }
    }

    pub fn slope(&self) -> Option<f64> {
        if self.xx == 0. {
            return None;
        }
        let slope = self.xy / self.xx;
        let ratio = self.y.unit / self.x.unit;
        Some(if ratio.is_normal() {
            slope * ratio
        } else {
            slope * self.y.unit / self.x.unit
        })
    }

    pub fn predict(&self, x: f64) -> Option<f64> {
        if self.xx == 0. {
            return None;
        }
        let slope = self.xy / self.xx;
        let offset = (-slope).mul_add(self.x.residual, self.y.residual);
        let distance = x / self.x.unit - self.x.mean;
        let y = slope.mul_add(distance, self.y.mean) + offset;
        Some(if y.is_finite() {
            y * self.y.unit
        } else {
            let intercept = ((-slope).mul_add(self.x.mean, self.y.mean) + offset) * self.y.unit;
            self.slope()?.mul_add(x, intercept)
        })
    }
}
