//! Даты и время.

use super::{Arguments, Function, deep, plain};
use crate::fault::Fault;
use crate::value::date::{self, Moment};
use crate::value::{Rules, Value};

type Output = Result<Value, Fault>;

pub(super) static TABLE: &[Function] = &[
    deep("date", &[], 0, |machine, _| {
        Ok(Value::Date(machine.host.now().floor()))
    }),
    plain("dateadd", &["interval", "number", "date"], 3, add),
    plain(
        "datediff",
        &[
            "interval",
            "date1",
            "date2",
            "firstdayofweek",
            "firstweekofyear",
        ],
        3,
        difference,
    ),
    plain(
        "datepart",
        &["interval", "date", "firstdayofweek", "firstweekofyear"],
        2,
        part,
    ),
    plain("dateserial", &["year", "month", "day"], 3, |rules, own| {
        let own = Arguments::new(rules, own);
        let year = i64::from(own.long(0)?);
        let year = match year {
            0..=29 => year + 2000,
            30..=99 => year + 1900,
            year => year,
        };
        let date = date::date(year, i64::from(own.long(1)?), i64::from(own.long(2)?));
        date.map(Value::Date).ok_or(Fault::ARGUMENT)
    }),
    plain("datevalue", &["date"], 1, |rules, own| {
        Ok(Value::Date(moment(rules, own, 0)?.0.trunc()))
    }),
    plain("day", &["date"], 1, |rules, own| {
        field(rules, own, |own| own.day)
    }),
    plain("hour", &["time"], 1, |rules, own| {
        field(rules, own, |own| own.hour)
    }),
    plain("minute", &["time"], 1, |rules, own| {
        field(rules, own, |own| own.minute)
    }),
    plain("month", &["date"], 1, |rules, own| {
        field(rules, own, |own| own.month)
    }),
    plain("monthname", &["month", "abbreviate"], 1, |rules, own| {
        let own = Arguments::new(rules, own);
        let at = own.size(0)?.checked_sub(1).ok_or(Fault::ARGUMENT)?;
        let name = month_name(at, own.truth_or(1, false)?, rules).ok_or(Fault::ARGUMENT)?;
        Ok(Value::text(name))
    }),
    deep("now", &[], 0, |machine, _| {
        // Доли секунды VBA в `Now` не показывает.
        let now = machine.host.now();
        Ok(Value::Date((now * 86_400.0).floor() / 86_400.0))
    }),
    plain("second", &["time"], 1, |rules, own| {
        field(rules, own, |own| own.second)
    }),
    deep("time", &[], 0, |machine, _| {
        let now = machine.host.now().fract();
        Ok(Value::Date((now * 86_400.0).floor() / 86_400.0))
    }),
    deep("timer", &[], 0, |machine, _| {
        Ok(Value::Single(
            (machine.host.now().fract() * 86_400.0) as f32,
        ))
    }),
    plain(
        "timeserial",
        &["hour", "minute", "second"],
        3,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let own = |at| own.long(at).map(i64::from);
            Ok(Value::Date(date::time(own(0)?, own(1)?, own(2)?)))
        },
    ),
    plain("timevalue", &["time"], 1, |rules, own| {
        Ok(Value::Date(moment(rules, own, 0)?.0.fract().abs()))
    }),
    plain("weekday", &["date", "firstdayofweek"], 1, |rules, own| {
        if matches!(own[0], Value::Null) {
            return Ok(Value::Null);
        }
        let week = Week::of(&Arguments::new(rules, own), 1, usize::MAX)?;
        Ok(Value::Integer(week.day(moment(rules, own, 0)?.1) as i16))
    }),
    plain(
        "weekdayname",
        &["weekday", "abbreviate", "firstdayofweek"],
        1,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let day = own.long(0)?;
            if !(1..=7).contains(&day) {
                return Err(Fault::ARGUMENT);
            }
            let week = Week::of(&own, 2, usize::MAX)?;
            let day = (i64::from(day) + week.first - 2).rem_euclid(7);
            Ok(Value::text(day_name(
                day as usize,
                own.truth_or(1, false)?,
                rules,
            )))
        },
    ),
    plain("year", &["date"], 1, |rules, own| {
        field(rules, own, |own| own.year)
    }),
];

const MONTHS: [(&str, &str); 12] = [
    ("Январь", "January"),
    ("Февраль", "February"),
    ("Март", "March"),
    ("Апрель", "April"),
    ("Май", "May"),
    ("Июнь", "June"),
    ("Июль", "July"),
    ("Август", "August"),
    ("Сентябрь", "September"),
    ("Октябрь", "October"),
    ("Ноябрь", "November"),
    ("Декабрь", "December"),
];

/// Первым идёт воскресенье.
const DAYS: [(&str, &str, &str); 7] = [
    ("воскресенье", "Вс", "Sunday"),
    ("понедельник", "Пн", "Monday"),
    ("вторник", "Вт", "Tuesday"),
    ("среда", "Ср", "Wednesday"),
    ("четверг", "Чт", "Thursday"),
    ("пятница", "Пт", "Friday"),
    ("суббота", "Сб", "Saturday"),
];

/// Месяц с нуля.
pub(super) fn month_name(at: usize, is_short: bool, rules: Rules) -> Option<String> {
    let (russian, english) = MONTHS.get(at)?;
    let name: &str = rules.locale.language.pick(russian, english);
    Some(match is_short {
        true => name.chars().take(3).collect(),
        false => name.to_string(),
    })
}

/// День недели с нуля, первым воскресенье.
pub(super) fn day_name(at: usize, is_short: bool, rules: Rules) -> String {
    let (long, short, english) = DAYS[at % 7];
    match is_short {
        true => rules.locale.language.pick(short, &english[..3]).to_owned(),
        false => rules.locale.language.pick(long, english).to_owned(),
    }
}

/// С какого дня начинается неделя и какая неделя первая в году.
#[derive(Debug, Clone, Copy)]
pub(super) struct Week {
    /// Воскресенье — 1.
    first: i64,
    rule: i64,
}

impl Default for Week {
    fn default() -> Self {
        Self { first: 1, rule: 1 }
    }
}

impl Week {
    pub(super) fn of(own: &Arguments<'_>, first: usize, rule: usize) -> Result<Self, Fault> {
        let first = i64::from(own.long_or(first, 1)?);
        let rule = i64::from(own.long_or(rule, 1)?);
        if !(0..=7).contains(&first) || !(0..=3).contains(&rule) {
            return Err(Fault::ARGUMENT);
        }
        // Ноль — как в системе: по-русски неделя начинается в понедельник.
        let system = if own.locale.is_american() { 1 } else { 2 };
        Ok(Self {
            first: if first == 0 { system } else { first },
            rule: rule.max(1),
        })
    }

    /// Номер дня в неделе с единицы.
    pub(super) fn day(self, own: Moment) -> i64 {
        (own.weekday() - self.first).rem_euclid(7) + 1
    }

    /// Начало первой недели года.
    fn start(self, year: i64) -> Option<f64> {
        let first = date::date(year, 1, 1)?;
        let day = self.day(Moment::of(first)?);
        let start = first - (day - 1) as f64;
        // Сколько дней года попало в неделю с 1 января.
        let own = 8 - day;
        let is_first = match self.rule {
            1 => true,
            2 => own >= 4,
            _ => own == 7,
        };
        Some(if is_first { start } else { start + 7.0 })
    }

    pub(super) fn number(self, own: Moment) -> Option<i64> {
        let day = date::date(own.year, own.month, own.day)?;
        let mut start = self.start(own.year)?;
        if day < start {
            start = self.start(own.year - 1)?;
        } else if self.rule != 1 && self.start(own.year + 1).is_some_and(|next| day >= next) {
            start = self.start(own.year + 1)?;
        }
        Some(((day - start) / 7.0) as i64 + 1)
    }
}

fn moment(rules: Rules, own: &[Value], at: usize) -> Result<(f64, Moment), Fault> {
    let value = own.get(at).ok_or(Fault::OPTIONAL)?.to_date(rules.locale)?;
    Ok((value, Moment::of(value).ok_or(Fault::TYPE)?))
}

fn field(rules: Rules, own: &[Value], get: fn(Moment) -> i64) -> Output {
    if matches!(own[0], Value::Null) {
        return Ok(Value::Null);
    }
    Ok(Value::Integer(get(moment(rules, own, 0)?.1) as i16))
}

fn add(rules: Rules, own: &[Value]) -> Output {
    let arguments = Arguments::new(rules, own);
    if arguments.is_null(2) {
        return Ok(Value::Null);
    }
    let kind = arguments.text(0)?.to_lowercase();
    // Дробная часть отбрасывается, а не округляется.
    let count = arguments.number(1)?.trunc();
    let (value, own) = moment(rules, own, 2)?;
    let limit = 4e9;
    if count.abs() > limit {
        return Err(Fault::ARGUMENT);
    }
    let months = |count: i64| {
        let at = own.year * 12 + own.month - 1 + count;
        let (year, month) = (at.div_euclid(12), at.rem_euclid(12) + 1);
        // 31 января плюс месяц — последнее число февраля.
        let day = own.day.min(date::month_length(year, month));
        date::date(year, month, day).map(|date| date::join(date, value.fract().abs()))
    };
    let days = |days: f64| {
        // Счёт идёт в секундах: доли суток накапливают ошибку.
        let from = value.trunc() * 86_400.0 + (value.fract().abs() * 86_400.0).round();
        let total = from + (days * 86_400.0).round();
        let (day, second) = (total.div_euclid(86_400.0), total.rem_euclid(86_400.0));
        Some(date::join(day, second / 86_400.0))
    };
    let whole = count as i64;
    let output = match kind.as_str() {
        "yyyy" => months(whole.saturating_mul(12)),
        "q" => months(whole.saturating_mul(3)),
        "m" => months(whole),
        "d" | "y" | "w" => days(count),
        "ww" => days(count * 7.0),
        "h" => days(count / 24.0),
        "n" => days(count / 1440.0),
        "s" => days(count / 86_400.0),
        _ => return Err(Fault::ARGUMENT),
    };
    let output = output.filter(|own| Moment::of(*own).is_some());
    output.map(Value::Date).ok_or(Fault::ARGUMENT)
}

fn difference(rules: Rules, own: &[Value]) -> Output {
    let arguments = Arguments::new(rules, own);
    if arguments.is_null(1) || arguments.is_null(2) {
        return Ok(Value::Null);
    }
    let kind = arguments.text(0)?.to_lowercase();
    let week = Week::of(&arguments, 3, 4)?;
    let ((from, one), (to, two)) = (moment(rules, own, 1)?, moment(rules, own, 2)?);
    let days = to.trunc() - from.trunc();
    let seconds = |own: Moment| own.hour * 3600 + own.minute * 60 + own.second;
    let hours = |own: f64, moment: Moment| own.trunc() as i64 * 24 + moment.hour;
    let months = (two.year - one.year) * 12 + two.month - one.month;
    let value = match kind.as_str() {
        "yyyy" => two.year - one.year,
        "q" => (two.year * 4 + (two.month - 1) / 3) - (one.year * 4 + (one.month - 1) / 3),
        "m" => months,
        "d" | "y" => days as i64,
        "w" => days as i64 / 7,
        // Сколько раз между датами началась неделя.
        "ww" => {
            let start = |own: f64, moment| own.trunc() as i64 - week.day(moment);
            (start(to, two) - start(from, one)) / 7
        }
        "h" => hours(to, two) - hours(from, one),
        "n" => (hours(to, two) - hours(from, one)) * 60 + two.minute - one.minute,
        "s" => days as i64 * 86_400 + seconds(two) - seconds(one),
        _ => return Err(Fault::ARGUMENT),
    };
    i32::try_from(value)
        .map(Value::Long)
        .map_err(|_| Fault::OVERFLOW)
}

fn part(rules: Rules, own: &[Value]) -> Output {
    let arguments = Arguments::new(rules, own);
    if arguments.is_null(1) {
        return Ok(Value::Null);
    }
    let kind = arguments.text(0)?.to_lowercase();
    let week = Week::of(&arguments, 2, 3)?;
    let own = moment(rules, own, 1)?.1;
    let value = match kind.as_str() {
        "yyyy" => own.year,
        "q" => (own.month - 1) / 3 + 1,
        "m" => own.month,
        "y" => day_of_year(own).ok_or(Fault::ARGUMENT)?,
        "d" => own.day,
        "w" => week.day(own),
        "ww" => week.number(own).ok_or(Fault::ARGUMENT)?,
        "h" => own.hour,
        "n" => own.minute,
        "s" => own.second,
        _ => return Err(Fault::ARGUMENT),
    };
    Ok(Value::Integer(value as i16))
}

pub(super) fn day_of_year(own: Moment) -> Option<i64> {
    let start = date::date(own.year, 1, 1)?;
    Some((date::date(own.year, own.month, own.day)? - start) as i64 + 1)
}
