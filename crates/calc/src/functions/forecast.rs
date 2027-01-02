//! Прогноз временного ряда: семейство FORECAST.ETS.

use super::Row;
use crate::coerce;
use crate::datetime;
use crate::eval::Call;
use crate::numeric::distribution;
use crate::numeric::smoothing::{Smoothing, detect_season};
use crate::value::{ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("FORECAST.ETS", "srrs?s?s?", |c| {
        let series = Series::read(c, 1, 2, 4, 5)?;
        let model = series.model(c, 3)?;
        let target = c.number(0)?;
        series.at(target, |steps| {
            if steps == 0 {
                series.last_value()
            } else {
                model.forecast(steps)
            }
        })
    }),
    ("FORECAST.ETS.CONFINT", "srrs?s?s?s?", |c| {
        let series = Series::read(c, 1, 2, 5, 6)?;
        let model = series.model(c, 4)?;
        let level = c.number_or(3, 0.95)?;
        if level <= 0.0 || level >= 1.0 {
            return Err(ErrorKind::Num);
        }
        let quantile = distribution::normal_inv(0.5 + level / 2.0);
        let target = c.number(0)?;
        series.at(target, |steps| {
            if steps == 0 {
                0.0
            } else {
                quantile * model.deviation(steps)
            }
        })
    }),
    ("FORECAST.ETS.SEASONALITY", "rrs?s?", |c| {
        let series = Series::read(c, 0, 1, 2, 3)?;
        let period = detect_season(&series.values);
        Ok(Value::Number(if period == 1 { 0.0 } else { period as f64 }))
    }),
    ("FORECAST.ETS.STAT", "rrss?s?s?", |c| {
        let series = Series::read(c, 0, 1, 4, 5)?;
        let model = series.model(c, 3)?;
        Ok(Value::number(match c.integer(2)? {
            1 => model.alpha,
            2 => model.beta,
            3 => model.gamma,
            4 => model.scaled(&series.values),
            5 => model.symmetric(&series.values),
            6 => model.mean_absolute(),
            7 => model.root_mean_square(),
            8 => series.step,
            _ => return Err(ErrorKind::Num),
        }))
    }),
];

/// Ряд с постоянным шагом.
struct Series {
    values: Vec<f64>,
    last: f64,
    step: f64,
    /// Шаг измеряется месяцами, а не днями.
    monthly: bool,
}

/// Номер месяца от начала летоисчисления, если время хранит календарные даты.
fn month_index(serial: f64) -> Option<(f64, u32)> {
    let date = datetime::from_serial(serial)?;
    Some((
        f64::from(date.year) * 12.0 + f64::from(date.month),
        date.day,
    ))
}

impl Series {
    fn read(
        call: &mut Call<'_, '_>,
        values: usize,
        times: usize,
        completion: usize,
        aggregation: usize,
    ) -> Result<Self, ErrorKind> {
        let language = call.language();
        let (values, times) = (call.array(values)?, call.array(times)?);
        if values.len() != times.len() {
            return Err(ErrorKind::Na);
        }
        let mut points = Vec::with_capacity(values.len());
        for (time, value) in times.cells().iter().zip(values.cells()) {
            points.push((
                coerce::to_number(time, language)?,
                coerce::to_number(value, language)?,
            ));
        }
        points.sort_by(|a, b| a.0.total_cmp(&b.0));
        let interpolate = call.integer_or(completion, 1)? != 0;
        let aggregation = call.integer_or(aggregation, 1)?;
        let mut merged: Vec<(f64, f64)> = Vec::new();
        for group in points.chunk_by(|a, b| a.0 == b.0) {
            let numbers: Vec<f64> = group.iter().map(|point| point.1).collect();
            merged.push((group[0].0, aggregate(numbers, aggregation)?));
        }
        if merged.len() < 2 {
            return Err(ErrorKind::Num);
        }
        let months: Option<Vec<(f64, u32)>> =
            merged.iter().map(|point| month_index(point.0)).collect();
        let monthly = months.as_ref().is_some_and(|months| {
            months.iter().all(|month| month.1 == months[0].1)
                && months.windows(2).all(|m| m[1].0 > m[0].0)
        }) && merged[1].0 - merged[0].0 >= 28.0;
        let position = |time: f64| {
            if monthly {
                month_index(time).map_or(time, |m| m.0)
            } else {
                time
            }
        };
        let step = merged
            .windows(2)
            .map(|pair| position(pair[1].0) - position(pair[0].0))
            .fold(f64::INFINITY, f64::min);
        let first = position(merged[0].0);
        let last = merged[merged.len() - 1].0;
        let intervals = ((position(last) - first) / step).round();
        if !intervals.is_finite() || intervals > 2.0 * merged.len() as f64 {
            return Err(ErrorKind::Num);
        }
        let total = intervals as usize + 1;
        // Не больше 30 процентов точек могут отсутствовать.
        if merged.len() * 10 < total * 7 {
            return Err(ErrorKind::Num);
        }
        let mut output = Vec::with_capacity(total);
        for (time, value) in &merged {
            let place = (position(*time) - first) / step;
            if (place - place.round()).abs() > 1e-6 {
                return Err(ErrorKind::Num);
            }
            let missing = place.round() as usize - output.len();
            let previous = output.last().copied().unwrap_or(*value);
            for index in 1..=missing {
                let share = index as f64 / (missing as f64 + 1.0);
                output.push(if interpolate {
                    previous + (value - previous) * share
                } else {
                    0.0
                });
            }
            output.push(*value);
        }
        Ok(Self {
            values: output,
            last,
            step,
            monthly,
        })
    }

    fn last_value(&self) -> f64 {
        self.values[self.values.len() - 1]
    }

    fn model(&self, call: &mut Call<'_, '_>, index: usize) -> Result<Smoothing, ErrorKind> {
        let season = match call.integer_or(index, 1)? {
            0 => 1,
            1 => detect_season(&self.values),
            season @ 2..=8760 => season as usize,
            _ => return Err(ErrorKind::Num),
        };
        Ok(Smoothing::fit(&self.values, season))
    }

    /// Значение в момент между целыми шагами берётся по прямой.
    fn at(&self, target: f64, value: impl Fn(usize) -> f64) -> Output {
        let steps = if self.monthly {
            let (Some(to), Some(from)) = (month_index(target), month_index(self.last)) else {
                return Err(ErrorKind::Num);
            };
            (to.0 - from.0 + (f64::from(to.1) - f64::from(from.1)) / 31.0) / self.step
        } else {
            (target - self.last) / self.step
        };
        if !(0.0..=1e6).contains(&steps) {
            return Err(ErrorKind::Num);
        }
        let (whole, part) = (steps.floor() as usize, steps.fract());
        let low = value(whole);
        Ok(Value::number(if part < 1e-9 {
            low
        } else {
            low + (value(whole + 1) - low) * part
        }))
    }
}

fn aggregate(mut numbers: Vec<f64>, kind: i64) -> Result<f64, ErrorKind> {
    let count = numbers.len() as f64;
    let sum: f64 = numbers.iter().sum();
    Ok(match kind {
        1 => sum / count,
        2 | 3 => count,
        4 => numbers.into_iter().fold(f64::NEG_INFINITY, f64::max),
        5 => {
            numbers.sort_by(f64::total_cmp);
            let middle = numbers.len() / 2;
            if numbers.len().is_multiple_of(2) {
                (numbers[middle - 1] + numbers[middle]) / 2.0
            } else {
                numbers[middle]
            }
        }
        6 => numbers.into_iter().fold(f64::INFINITY, f64::min),
        7 => sum,
        _ => return Err(ErrorKind::Num),
    })
}
