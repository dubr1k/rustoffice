//! Ряд дат по дням, рабочим дням, месяцам и годам.

use ro_calc::datetime::{Date, add_months, days_in_month, from_serial, to_serial, weekday};

use super::DateUnit;

pub(super) struct Calendar {
    first: f64,
    last: f64,
    count: i64,
    unit: DateUnit,
    step: i64,
    /// Образец состоит из последних дней месяца, ряд продолжает их же.
    is_month_end: bool,
    epoch: f64,
}

impl Calendar {
    pub fn new(dates: &[f64], unit: DateUnit, step: i32, epoch: f64) -> Self {
        Self {
            first: dates[0],
            last: dates[dates.len() - 1],
            count: dates.len() as i64,
            unit,
            step: i64::from(step),
            is_month_end: false,
            epoch,
        }
    }

    /// Даты через равное число месяцев: 1 января, 1 февраля или концы месяцев.
    pub fn guess(serials: &[f64], epoch: f64) -> Option<Self> {
        let dates: Vec<Date> = serials
            .iter()
            .map(|serial| from_serial(serial + epoch))
            .collect::<Option<_>>()?;
        let months = |date: &Date| i64::from(date.year) * 12 + i64::from(date.month);
        let steps: Vec<i64> = dates
            .windows(2)
            .map(|pair| months(&pair[1]) - months(&pair[0]))
            .collect();
        let step = *steps.first().filter(|step| **step != 0)?;
        let time = |serial: &f64| ((serial - serial.floor()) * 86_400.0).round();
        let is_even = steps.iter().all(|other| *other == step)
            && serials
                .iter()
                .all(|serial| time(serial) == time(&serials[0]));
        let is_month_end = dates
            .iter()
            .all(|date| date.day == days_in_month(date.year, date.month));
        let same_day = dates.iter().all(|date| date.day == dates[0].day);
        (is_even && (same_day || is_month_end)).then(|| Self {
            step,
            is_month_end,
            ..Self::new(serials, DateUnit::Month, 1, epoch)
        })
    }

    /// `None` — дата за пределами календаря Excel.
    pub fn at(&self, order: i64) -> Option<f64> {
        let (base, steps) = match order < 0 {
            true => (self.first, order),
            false => (self.last, order - self.count + 1),
        };
        let serial = base + self.epoch;
        let moved = match self.unit {
            DateUnit::Day => serial + (steps * self.step) as f64,
            DateUnit::Weekday => working_days(serial, steps * self.step),
            DateUnit::Month => self.months(serial, steps * self.step)?,
            DateUnit::Year => self.months(serial, steps * self.step * 12)?,
        };
        from_serial(moved)?;
        Some(moved - self.epoch).filter(|serial| *serial >= 0.0)
    }

    fn months(&self, serial: f64, months: i64) -> Option<f64> {
        let mut date = add_months(from_serial(serial)?, months)?;
        if self.is_month_end {
            date.day = days_in_month(date.year, date.month);
        }
        Some(to_serial(date) + serial - serial.floor())
    }
}

/// Сдвиг на рабочие дни. С выходного счёт начинается с ближайшего буднего дня.
fn working_days(serial: f64, days: i64) -> f64 {
    let is_free = |serial: f64| matches!(weekday(serial), 0 | 6);
    let direction = if days < 0 { -1.0 } else { 1.0 };
    let weeks = days / 5;
    let mut serial = serial;
    if weeks != 0 {
        // Полные недели пропускаются сразу, поэтому длинный ряд не замедляется.
        while is_free(serial) {
            serial -= direction;
        }
        serial += (weeks * 7) as f64;
    }
    for _ in 0..(days % 5).abs() {
        serial += direction;
        while is_free(serial) {
            serial += direction;
        }
    }
    serial
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_month_ends_and_skips_weekends() {
        let day = |year, month, day| to_serial(Date { year, month, day });
        let ends = Calendar::guess(&[day(2026, 1, 31), day(2026, 2, 28)], 0.0).unwrap();
        assert_eq!(ends.at(2), Some(day(2026, 3, 31)));
        let monthly = Calendar::new(&[day(2026, 1, 31)], DateUnit::Month, 1, 0.0);
        assert_eq!(monthly.at(1), Some(day(2026, 2, 28)));
        assert_eq!(monthly.at(2), Some(day(2026, 3, 31)));
        // 18 декабря 2026 года — пятница.
        let work = Calendar::new(&[day(2026, 12, 18)], DateUnit::Weekday, 1, 0.0);
        assert_eq!(work.at(1), Some(day(2026, 12, 21)));
        assert_eq!(work.at(5), Some(day(2026, 12, 25)));
        assert_eq!(work.at(6), Some(day(2026, 12, 28)));
        assert_eq!(work.at(-1), Some(day(2026, 12, 17)));
        assert!(Calendar::guess(&[day(2026, 1, 1), day(2026, 1, 8)], 0.0).is_none());
    }
}
