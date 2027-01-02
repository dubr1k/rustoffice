//! Отбор дат сводной по времени: «сегодня», «в этом месяце», «в мае».

use std::ops::Range;

use ro_calc::datetime::{Date, add_months, from_serial, month_names, to_serial, weekday};
use ro_i18n::{Language, tr};

/// Единица времени, которую считают от сегодняшнего дня.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PeriodUnit {
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

/// Отрезок времени. Относительные отрезки сдвигаются при обновлении сводной.
#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum PivotPeriod {
    /// Прошлый отрезок −1, нынешний 0, следующий 1.
    Near { unit: PeriodUnit, shift: i8 },
    /// С начала года по сегодняшний день.
    YearToDate,
    /// Квартал любого года, от 1 до 4.
    Quarter(u8),
    /// Месяц любого года, от 1 до 12.
    Month(u8),
}

impl PeriodUnit {
    pub const ALL: [Self; 5] = [
        Self::Day,
        Self::Week,
        Self::Month,
        Self::Quarter,
        Self::Year,
    ];
}

impl PivotPeriod {
    /// Все отрезки в том порядке, в котором их показывает список.
    pub fn all() -> impl Iterator<Item = Self> {
        let near = PeriodUnit::ALL
            .into_iter()
            .flat_map(|unit| [1, 0, -1].map(|shift| Self::Near { unit, shift }));
        near.chain([Self::YearToDate])
            .chain((1..=4).map(Self::Quarter))
            .chain((1..=12).map(Self::Month))
    }

    pub fn title(self, language: Language) -> String {
        let text = match self {
            Self::Near { unit, shift } => {
                let russian = match unit {
                    PeriodUnit::Day => ["вчера", "сегодня", "завтра"],
                    PeriodUnit::Week => {
                        ["на прошлой неделе", "на этой неделе", "на следующей неделе"]
                    }
                    PeriodUnit::Month => {
                        ["в прошлом месяце", "в этом месяце", "в следующем месяце"]
                    }
                    PeriodUnit::Quarter => [
                        "в прошлом квартале",
                        "в этом квартале",
                        "в следующем квартале",
                    ],
                    PeriodUnit::Year => ["в прошлом году", "в этом году", "в следующем году"],
                };
                let english = match unit {
                    PeriodUnit::Day => ["yesterday", "today", "tomorrow"],
                    PeriodUnit::Week => ["last week", "this week", "next week"],
                    PeriodUnit::Month => ["last month", "this month", "next month"],
                    PeriodUnit::Quarter => ["last quarter", "this quarter", "next quarter"],
                    PeriodUnit::Year => ["last year", "this year", "next year"],
                };
                language.pick(russian, english)[(shift.signum() + 1) as usize]
            }
            Self::YearToDate => language.pick("с начала года", "year to date"),
            Self::Quarter(quarter) => {
                return tr!(language, "{quarter}-й квартал", "quarter {quarter}");
            }
            Self::Month(month) => {
                let names = month_names(language);
                let at = usize::from(month.saturating_sub(1)).min(11);
                return match language {
                    Language::Russian => names[at].to_lowercase(),
                    Language::English => names[at].to_owned(),
                };
            }
        };
        text.to_owned()
    }

    /// Входит ли день в отрезок. Дни заданы в системе 1900.
    pub(super) fn has(self, day: f64, today: f64) -> bool {
        let day = day.floor();
        let Some(date) = from_serial(day) else {
            return false;
        };
        match self {
            Self::Quarter(quarter) => (date.month - 1) / 3 + 1 == u32::from(quarter),
            Self::Month(month) => date.month == u32::from(month),
            _ => self.span(today).is_some_and(|span| span.contains(&day)),
        }
    }

    /// Первый день отрезка и день после последнего.
    fn span(self, today: f64) -> Option<Range<f64>> {
        let today = today.floor();
        let date = from_serial(today)?;
        let month = |month: u32, shift: i64| {
            let first = Date {
                day: 1,
                month,
                ..date
            };
            add_months(first, shift).map(to_serial)
        };
        let months = |first: u32, count: i64, shift: i8| {
            let shift = i64::from(shift) * count;
            Some(month(first, shift)?..month(first, shift + count)?)
        };
        match self {
            Self::Near { unit, shift } => match unit {
                PeriodUnit::Day => {
                    let day = today + f64::from(shift);
                    Some(day..day + 1.0)
                }
                // Неделя начинается с воскресенья, как в условном
                // форматировании Excel.
                PeriodUnit::Week => {
                    let first = today - f64::from(weekday(today)) + 7.0 * f64::from(shift);
                    Some(first..first + 7.0)
                }
                PeriodUnit::Month => months(date.month, 1, shift),
                PeriodUnit::Quarter => months((date.month - 1) / 3 * 3 + 1, 3, shift),
                PeriodUnit::Year => months(1, 12, shift),
            },
            Self::YearToDate => Some(month(1, 0)?..today + 1.0),
            Self::Quarter(_) | Self::Month(_) => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, day: u32) -> f64 {
        to_serial(Date { year, month, day })
    }

    #[test]
    fn periods_follow_the_current_day() {
        // Суббота, 2 января 2027 года.
        let today = day(2027, 1, 2) + 0.6;
        let near = |unit, shift| PivotPeriod::Near { unit, shift };
        for (period, first, last) in [
            (near(PeriodUnit::Day, -1), day(2027, 1, 1), day(2027, 1, 1)),
            (
                near(PeriodUnit::Week, 0),
                day(2026, 12, 27),
                day(2027, 1, 2),
            ),
            (near(PeriodUnit::Week, 1), day(2027, 1, 3), day(2027, 1, 9)),
            (
                near(PeriodUnit::Month, -1),
                day(2026, 12, 1),
                day(2026, 12, 31),
            ),
            (
                near(PeriodUnit::Quarter, -1),
                day(2026, 10, 1),
                day(2026, 12, 31),
            ),
            (
                near(PeriodUnit::Quarter, 0),
                day(2027, 1, 1),
                day(2027, 3, 31),
            ),
            (
                near(PeriodUnit::Year, 1),
                day(2028, 1, 1),
                day(2028, 12, 31),
            ),
            (PivotPeriod::YearToDate, day(2027, 1, 1), day(2027, 1, 2)),
        ] {
            let has = |day: f64| period.has(day, today);
            assert!(has(first) && has(last + 0.9), "{period:?}");
            assert!(!has(first - 0.1) && !has(last + 1.0), "{period:?}");
        }
        assert!(PivotPeriod::Month(5).has(day(1999, 5, 31), today));
        assert!(!PivotPeriod::Quarter(1).has(day(2027, 4, 1), today));
        assert_eq!(PivotPeriod::all().count(), 32);
    }
}
