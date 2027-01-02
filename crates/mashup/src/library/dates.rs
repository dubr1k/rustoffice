//! Даты, время и промежутки.

use super::convert::split;
use super::time_text::{self, Moment};
use super::{Arguments, Row, option};
use crate::culture::Culture;
use crate::eval::Eval;
use crate::fault::Fault;
use crate::moment::{
    self, TICKS_PER_DAY, TICKS_PER_HOUR, TICKS_PER_MINUTE, TICKS_PER_SECOND, add_months, civil,
    day_number, month_length, weekday,
};
use crate::value::{Cell, Record, Value};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

macro_rules! unit {
    ($unit:ident, $add:literal, $start:literal, $end:literal) => {
        [
            ($add, 2, 2, |_, a| {
                let count = a.at(1);
                if count.is_null() {
                    return Ok(Value::Null);
                }
                let count = a.number(1)?.trunc() as i64;
                moved(a.at(0), None, |day| add(Unit::$unit, day, count))
            }),
            ($start, 1, 2, |e, a| {
                let first = first_day(e, a, 1)?;
                moved(a.at(0), Some(0), |day| Some(start(Unit::$unit, day, first)))
            }),
            ($end, 1, 2, |e, a| {
                let first = first_day(e, a, 1)?;
                moved(a.at(0), Some(TICKS_PER_DAY - 1), |day| {
                    add(Unit::$unit, start(Unit::$unit, day, first), 1).map(|next| next - 1)
                })
            }),
        ]
    };
}

macro_rules! near {
    ($unit:ident, $current:literal, $next:literal, $next_n:literal, $previous:literal, $previous_n:literal) => {
        [
            ($current, 1, 1, |e, a| near(e, a, Unit::$unit, 0, 0)),
            ($next, 1, 1, |e, a| near(e, a, Unit::$unit, 1, 1)),
            ($next_n, 2, 2, |e, a| {
                let count = a.count(1)? as i64;
                near(e, a, Unit::$unit, 1, count)
            }),
            ($previous, 1, 1, |e, a| near(e, a, Unit::$unit, -1, -1)),
            ($previous_n, 2, 2, |e, a| {
                let count = a.count(1)? as i64;
                near(e, a, Unit::$unit, -count, -1)
            }),
        ]
    };
}

const fn joined<const N: usize>(groups: &[&[Row]]) -> [Row; N] {
    let mut output: [Row; N] = [("", 0, 0, |_, _| Ok(Value::Null)); N];
    let (mut group, mut at) = (0, 0);
    while group < groups.len() {
        let mut row = 0;
        while row < groups[group].len() {
            output[at] = groups[group][row];
            at += 1;
            row += 1;
        }
        group += 1;
    }
    output
}

const DAY: [Row; 3] = unit!(Day, "Date.AddDays", "Date.StartOfDay", "Date.EndOfDay");
const WEEK: [Row; 3] = unit!(Week, "Date.AddWeeks", "Date.StartOfWeek", "Date.EndOfWeek");
const MONTH: [Row; 3] = unit!(
    Month,
    "Date.AddMonths",
    "Date.StartOfMonth",
    "Date.EndOfMonth"
);
const QUARTER: [Row; 3] = unit!(
    Quarter,
    "Date.AddQuarters",
    "Date.StartOfQuarter",
    "Date.EndOfQuarter"
);
const YEAR: [Row; 3] = unit!(Year, "Date.AddYears", "Date.StartOfYear", "Date.EndOfYear");

const NEAR_DAY: [Row; 5] = near!(
    Day,
    "Date.IsInCurrentDay",
    "Date.IsInNextDay",
    "Date.IsInNextNDays",
    "Date.IsInPreviousDay",
    "Date.IsInPreviousNDays"
);
const NEAR_WEEK: [Row; 5] = near!(
    Week,
    "Date.IsInCurrentWeek",
    "Date.IsInNextWeek",
    "Date.IsInNextNWeeks",
    "Date.IsInPreviousWeek",
    "Date.IsInPreviousNWeeks"
);
const NEAR_MONTH: [Row; 5] = near!(
    Month,
    "Date.IsInCurrentMonth",
    "Date.IsInNextMonth",
    "Date.IsInNextNMonths",
    "Date.IsInPreviousMonth",
    "Date.IsInPreviousNMonths"
);
const NEAR_QUARTER: [Row; 5] = near!(
    Quarter,
    "Date.IsInCurrentQuarter",
    "Date.IsInNextQuarter",
    "Date.IsInNextNQuarters",
    "Date.IsInPreviousQuarter",
    "Date.IsInPreviousNQuarters"
);
const NEAR_YEAR: [Row; 5] = near!(
    Year,
    "Date.IsInCurrentYear",
    "Date.IsInNextYear",
    "Date.IsInNextNYears",
    "Date.IsInPreviousYear",
    "Date.IsInPreviousNYears"
);

const ALL: [Row; 15 + 25 + OTHER.len()] = joined(&[
    &DAY,
    &WEEK,
    &MONTH,
    &QUARTER,
    &YEAR,
    &NEAR_DAY,
    &NEAR_WEEK,
    &NEAR_MONTH,
    &NEAR_QUARTER,
    &NEAR_YEAR,
    OTHER,
]);

pub(super) const TABLE: &[Row] = &ALL;

/// Целая часть даты.
macro_rules! part {
    ($name:literal, $of:expr) => {
        ($name, 1, 1, |_, a| {
            let of: fn(i32) -> u32 = $of;
            Ok(day_of(a.at(0))?.map_or(Value::Null, |day| Value::Number(f64::from(of(day)))))
        })
    };
}

macro_rules! clock {
    ($name:literal, $of:expr) => {
        ($name, 1, 1, |_, a| {
            let of: fn(i64) -> f64 = $of;
            Ok(time_of(a.at(0))?.map_or(Value::Null, |time| Value::Number(of(time))))
        })
    };
}

macro_rules! span {
    ($name:literal, $of:expr) => {
        ($name, 1, 1, |_, a| {
            let of: fn(i64) -> f64 = $of;
            match a.at(0) {
                Value::Null => Ok(Value::Null),
                Value::Duration(ticks) => Ok(Value::Number(of(*ticks))),
                other => Err(super::wrong_type(other, "duration")),
            }
        })
    };
}

const OTHER: &[Row] = &[
    ("#date", 3, 3, |_, a| date(a).map(Value::Date)),
    ("#datetime", 6, 6, |_, a| {
        Ok(Value::DateTime(start_of(date(a)?) + time(&a[3..])?))
    }),
    ("#datetimezone", 8, 8, |_, a| {
        let offset = a.number(6)? * 60.0 + a.number(7)?;
        Ok(Value::DateTimeZone(
            start_of(date(a)?) + time(&a[3..])?,
            offset as i32,
        ))
    }),
    ("#duration", 4, 4, |_, a| {
        let total =
            a.number(0)? * 86_400.0 + a.number(1)? * 3_600.0 + a.number(2)? * 60.0 + a.number(3)?;
        Ok(Value::Duration(moment::seconds(total)))
    }),
    ("#time", 3, 3, |_, a| time(a).map(Value::Time)),
    part!("Date.Day", |day| civil(day).2),
    ("Date.DayOfWeek", 1, 2, |e, a| {
        let first = first_day(e, a, 1)?;
        Ok(day_of(a.at(0))?.map_or(Value::Null, |day| {
            Value::Number(f64::from((weekday(day) + 7 - first) % 7))
        }))
    }),
    ("Date.DayOfWeekName", 1, 2, |e, a| {
        let culture = a.culture(1, e)?;
        Ok(day_of(a.at(0))?.map_or(Value::Null, |day| Value::text(culture.day(weekday(day)))))
    }),
    part!("Date.DayOfYear", |day| {
        (day - start(Unit::Year, day, 0) + 1) as u32
    }),
    part!("Date.DaysInMonth", |day| {
        let (year, month, _) = civil(day);
        month_length(year, month)
    }),
    ("Date.IsInYearToDate", 1, 1, |e, a| {
        let today = today(e);
        Ok(day_of(a.at(0))?.map_or(Value::Null, |day| {
            Value::Logical(day <= today && day >= start(Unit::Year, today, 0))
        }))
    }),
    ("Date.IsLeapYear", 1, 1, |_, a| {
        Ok(day_of(a.at(0))?.map_or(Value::Null, |day| {
            Value::Logical(moment::is_leap(civil(day).0))
        }))
    }),
    part!("Date.Month", |day| civil(day).1),
    ("Date.MonthName", 1, 2, |e, a| {
        let culture = a.culture(1, e)?;
        Ok(day_of(a.at(0))?.map_or(Value::Null, |day| Value::text(culture.month(civil(day).1))))
    }),
    part!("Date.QuarterOfYear", |day| (civil(day).1 - 1) / 3 + 1),
    ("Date.ToRecord", 1, 1, |_, a| {
        let Some(day) = day_of(a.at(0))? else {
            return Ok(Value::Null);
        };
        record(&date_parts(day))
    }),
    ("Date.ToText", 1, 3, to_text),
    ("Date.WeekOfMonth", 1, 2, |e, a| {
        let first = first_day(e, a, 1)?;
        Ok(day_of(a.at(0))?.map_or(Value::Null, |day| {
            week(day, start(Unit::Month, day, 0), first)
        }))
    }),
    ("Date.WeekOfYear", 1, 2, |e, a| {
        let first = first_day(e, a, 1)?;
        Ok(day_of(a.at(0))?.map_or(Value::Null, |day| {
            week(day, start(Unit::Year, day, 0), first)
        }))
    }),
    part!("Date.Year", |day| civil(day).0 as u32),
    ("DateTime.AddZone", 2, 3, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let offset = zone(a, 1)?;
        match a.at(0) {
            Value::DateTime(ticks) => Ok(Value::DateTimeZone(*ticks, offset)),
            other => Err(super::wrong_type(other, "datetime")),
        }
    }),
    ("DateTime.Date", 1, 1, |_, a| {
        Ok(day_of(a.at(0))?.map_or(Value::Null, Value::Date))
    }),
    ("DateTime.FixedLocalNow", 0, 0, |e, _| {
        Ok(Value::DateTime(e.host.now().0))
    }),
    ("DateTime.IsInCurrentHour", 1, 1, |e, a| {
        close(e, a, TICKS_PER_HOUR, 0, 0)
    }),
    ("DateTime.IsInNextHour", 1, 1, |e, a| {
        close(e, a, TICKS_PER_HOUR, 1, 1)
    }),
    ("DateTime.IsInNextNHours", 2, 2, |e, a| {
        let count = a.count(1)? as i64;
        close(e, a, TICKS_PER_HOUR, 1, count)
    }),
    ("DateTime.IsInPreviousHour", 1, 1, |e, a| {
        close(e, a, TICKS_PER_HOUR, -1, -1)
    }),
    ("DateTime.IsInPreviousNHours", 2, 2, |e, a| {
        let count = a.count(1)? as i64;
        close(e, a, TICKS_PER_HOUR, -count, -1)
    }),
    ("DateTime.IsInCurrentMinute", 1, 1, |e, a| {
        close(e, a, TICKS_PER_MINUTE, 0, 0)
    }),
    ("DateTime.IsInNextMinute", 1, 1, |e, a| {
        close(e, a, TICKS_PER_MINUTE, 1, 1)
    }),
    ("DateTime.IsInNextNMinutes", 2, 2, |e, a| {
        let count = a.count(1)? as i64;
        close(e, a, TICKS_PER_MINUTE, 1, count)
    }),
    ("DateTime.IsInPreviousMinute", 1, 1, |e, a| {
        close(e, a, TICKS_PER_MINUTE, -1, -1)
    }),
    ("DateTime.IsInPreviousNMinutes", 2, 2, |e, a| {
        let count = a.count(1)? as i64;
        close(e, a, TICKS_PER_MINUTE, -count, -1)
    }),
    ("DateTime.IsInCurrentSecond", 1, 1, |e, a| {
        close(e, a, TICKS_PER_SECOND, 0, 0)
    }),
    ("DateTime.IsInNextSecond", 1, 1, |e, a| {
        close(e, a, TICKS_PER_SECOND, 1, 1)
    }),
    ("DateTime.IsInNextNSeconds", 2, 2, |e, a| {
        let count = a.count(1)? as i64;
        close(e, a, TICKS_PER_SECOND, 1, count)
    }),
    ("DateTime.IsInPreviousSecond", 1, 1, |e, a| {
        close(e, a, TICKS_PER_SECOND, -1, -1)
    }),
    ("DateTime.IsInPreviousNSeconds", 2, 2, |e, a| {
        let count = a.count(1)? as i64;
        close(e, a, TICKS_PER_SECOND, -count, -1)
    }),
    ("DateTimeZone.FromFileTime", 1, 1, |e, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let epoch = start_of(day_number(1601, 1, 1).unwrap_or(0));
        let utc = Value::DateTimeZone(epoch + a.number(0)? as i64, 0);
        switched(&utc, e.host.now().1)
    }),
    ("DateTime.FromFileTime", 1, 1, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let epoch = start_of(day_number(1601, 1, 1).unwrap_or(0));
        Ok(Value::DateTime(epoch + a.number(0)? as i64))
    }),
    ("DateTime.LocalNow", 0, 0, |e, _| {
        Ok(Value::DateTime(e.host.now().0))
    }),
    ("DateTime.Time", 1, 1, |_, a| {
        Ok(time_of(a.at(0))?.map_or(Value::Null, Value::Time))
    }),
    ("DateTime.ToRecord", 1, 1, moment_record),
    ("DateTime.ToText", 1, 3, to_text),
    ("DateTimeZone.FixedLocalNow", 0, 0, |e, _| {
        let (now, offset) = e.host.now();
        Ok(Value::DateTimeZone(now, offset))
    }),
    ("DateTimeZone.FixedUtcNow", 0, 0, |e, _| Ok(utc_now(e))),
    ("DateTimeZone.LocalNow", 0, 0, |e, _| {
        let (now, offset) = e.host.now();
        Ok(Value::DateTimeZone(now, offset))
    }),
    ("DateTimeZone.RemoveZone", 1, 1, |_, a| {
        match zoned(a.at(0))? {
            Some((ticks, _)) => Ok(Value::DateTime(ticks)),
            None => Ok(Value::Null),
        }
    }),
    ("DateTimeZone.SwitchZone", 2, 3, |_, a| {
        let offset = zone(a, 1)?;
        switched(a.at(0), offset)
    }),
    ("DateTimeZone.ToLocal", 1, 1, |e, a| {
        let offset = e.host.now().1;
        switched(a.at(0), offset)
    }),
    ("DateTimeZone.ToRecord", 1, 1, moment_record),
    ("DateTimeZone.ToText", 1, 3, to_text),
    ("DateTimeZone.ToUtc", 1, 1, |_, a| switched(a.at(0), 0)),
    ("DateTimeZone.UtcNow", 0, 0, |e, _| Ok(utc_now(e))),
    ("DateTimeZone.ZoneHours", 1, 1, |_, a| {
        Ok(zoned(a.at(0))?.map_or(Value::Null, |(_, offset)| {
            Value::Number(f64::from(offset / 60))
        }))
    }),
    ("DateTimeZone.ZoneMinutes", 1, 1, |_, a| {
        Ok(zoned(a.at(0))?.map_or(Value::Null, |(_, offset)| {
            Value::Number(f64::from(offset % 60))
        }))
    }),
    span!("Duration.Days", |ticks| (ticks / TICKS_PER_DAY) as f64),
    span!("Duration.Hours", |ticks| {
        (ticks % TICKS_PER_DAY / TICKS_PER_HOUR) as f64
    }),
    span!("Duration.Minutes", |ticks| {
        (ticks % TICKS_PER_HOUR / TICKS_PER_MINUTE) as f64
    }),
    span!("Duration.Seconds", |ticks| {
        (ticks % TICKS_PER_MINUTE) as f64 / TICKS_PER_SECOND as f64
    }),
    ("Duration.ToRecord", 1, 1, |_, a| match a.at(0) {
        Value::Null => Ok(Value::Null),
        Value::Duration(ticks) => record(&[
            ("Days", (ticks / TICKS_PER_DAY) as f64),
            ("Hours", (ticks % TICKS_PER_DAY / TICKS_PER_HOUR) as f64),
            (
                "Minutes",
                (ticks % TICKS_PER_HOUR / TICKS_PER_MINUTE) as f64,
            ),
            (
                "Seconds",
                (ticks % TICKS_PER_MINUTE) as f64 / TICKS_PER_SECOND as f64,
            ),
        ]),
        other => Err(super::wrong_type(other, "duration")),
    }),
    ("Duration.ToText", 1, 2, |_, a| match a.at(0) {
        Value::Null => Ok(Value::Null),
        Value::Duration(ticks) => Ok(Value::text(time_text::duration_text(*ticks))),
        other => Err(super::wrong_type(other, "duration")),
    }),
    span!("Duration.TotalDays", |ticks| {
        ticks as f64 / TICKS_PER_DAY as f64
    }),
    span!("Duration.TotalHours", |ticks| {
        ticks as f64 / TICKS_PER_HOUR as f64
    }),
    span!("Duration.TotalMinutes", |ticks| {
        ticks as f64 / TICKS_PER_MINUTE as f64
    }),
    span!("Duration.TotalSeconds", |ticks| {
        ticks as f64 / TICKS_PER_SECOND as f64
    }),
    ("Time.EndOfHour", 1, 1, |_, a| {
        timed(a.at(0), |ticks| {
            ticks - ticks.rem_euclid(TICKS_PER_HOUR) + TICKS_PER_HOUR - 1
        })
    }),
    clock!("Time.Hour", |ticks| f64::from(moment::split_time(ticks).0)),
    clock!("Time.Minute", |ticks| {
        f64::from(moment::split_time(ticks).1)
    }),
    clock!("Time.Second", |ticks| {
        (ticks % TICKS_PER_MINUTE) as f64 / TICKS_PER_SECOND as f64
    }),
    ("Time.StartOfHour", 1, 1, |_, a| {
        timed(a.at(0), |ticks| ticks - ticks.rem_euclid(TICKS_PER_HOUR))
    }),
    ("Time.ToRecord", 1, 1, |_, a| {
        let Some(time) = time_of(a.at(0))? else {
            return Ok(Value::Null);
        };
        record(&time_parts(time))
    }),
    ("Time.ToText", 1, 3, to_text),
];

fn out_of_range() -> Fault {
    Fault::expression(
        "такой даты или времени нет",
        "the date or time is out of range",
    )
}

fn start_of(day: i32) -> i64 {
    i64::from(day) * TICKS_PER_DAY
}

fn date(a: &[Value]) -> Result<i32, Fault> {
    let (year, month, day) = (a.number(0)?, a.number(1)?, a.number(2)?);
    let whole = |number: f64| number.fract() == 0.0 && (0.0..10_000.0).contains(&number);
    if !(whole(year) && whole(month) && whole(day)) {
        return Err(out_of_range());
    }
    day_number(year as i32, month as u32, day as u32).ok_or_else(out_of_range)
}

fn time(a: &[Value]) -> Result<i64, Fault> {
    let (hour, minute, second) = (a.number(0)?, a.number(1)?, a.number(2)?);
    let is_midnight = hour == 24.0 && minute == 0.0 && second == 0.0;
    if !(is_midnight
        || ((0.0..24.0).contains(&hour)
            && (0.0..60.0).contains(&minute)
            && (0.0..60.0).contains(&second)))
    {
        return Err(out_of_range());
    }
    Ok(hour as i64 * TICKS_PER_HOUR + minute as i64 * TICKS_PER_MINUTE + moment::seconds(second))
}

/// День любого значения с датой. `null` проходит насквозь.
pub(super) fn day_of(value: &Value) -> Result<Option<i32>, Fault> {
    Ok(match value {
        Value::Null => None,
        Value::Date(day) => Some(*day),
        Value::DateTime(ticks) | Value::DateTimeZone(ticks, _) => {
            Some(moment::split_moment(*ticks).0)
        }
        other => return Err(super::wrong_type(other, "date")),
    })
}

fn time_of(value: &Value) -> Result<Option<i64>, Fault> {
    Ok(match value {
        Value::Null => None,
        Value::Time(ticks) => Some(*ticks),
        Value::DateTime(ticks) | Value::DateTimeZone(ticks, _) => {
            Some(moment::split_moment(*ticks).1)
        }
        other => return Err(super::wrong_type(other, "time")),
    })
}

fn timed(value: &Value, change: impl Fn(i64) -> i64) -> Cell {
    Ok(match value {
        Value::Null => Value::Null,
        Value::Time(ticks) => Value::Time(change(*ticks)),
        Value::DateTime(ticks) => Value::DateTime(change(*ticks)),
        Value::DateTimeZone(ticks, offset) => Value::DateTimeZone(change(*ticks), *offset),
        other => return Err(super::wrong_type(other, "time")),
    })
}

/// Меняет день и, если задано, время. Тип значения сохраняется.
fn moved(value: &Value, time: Option<i64>, change: impl Fn(i32) -> Option<i32>) -> Cell {
    let Some(day) = day_of(value)? else {
        return Ok(Value::Null);
    };
    let day = change(day)
        .filter(|day| moment::is_day(i64::from(*day)))
        .ok_or_else(out_of_range)?;
    let ticks = |old: i64| start_of(day) + time.unwrap_or(moment::split_moment(old).1);
    Ok(match value {
        Value::DateTime(old) => Value::DateTime(ticks(*old)),
        Value::DateTimeZone(old, offset) => Value::DateTimeZone(ticks(*old), *offset),
        _ => Value::Date(day),
    })
}

fn add(unit: Unit, day: i32, count: i64) -> Option<i32> {
    match unit {
        Unit::Day => i32::try_from(i64::from(day).checked_add(count)?).ok(),
        Unit::Week => i32::try_from(i64::from(day).checked_add(count.checked_mul(7)?)?).ok(),
        Unit::Month => add_months(day, count),
        Unit::Quarter => add_months(day, count.checked_mul(3)?),
        Unit::Year => add_months(day, count.checked_mul(12)?),
    }
}

fn start(unit: Unit, day: i32, first: u32) -> i32 {
    let (year, month, date) = civil(day);
    let to_month = |month: u32| day_number(year, month, 1).unwrap_or(day);
    match unit {
        Unit::Day => day,
        Unit::Week => day - ((weekday(day) + 7 - first) % 7) as i32,
        Unit::Month => day - date as i32 + 1,
        Unit::Quarter => to_month((month - 1) / 3 * 3 + 1),
        Unit::Year => to_month(1),
    }
}

/// Первый день недели: аргумент или обычай региона.
fn first_day(eval: &Eval<'_>, a: &[Value], at: usize) -> Result<u32, Fault> {
    if a.has(at) {
        return Ok(a.count(at)? as u32 % 7);
    }
    let sunday = matches!(eval.culture.tag, "en-US" | "pt-BR" | "ja-JP");
    Ok(u32::from(!sunday))
}

fn week(day: i32, from: i32, first: u32) -> Value {
    let begin = start(Unit::Week, from, first);
    Value::Number(f64::from((day - begin) / 7 + 1))
}

fn today(eval: &Eval<'_>) -> i32 {
    moment::split_moment(eval.host.now().0).0
}

/// Попадает ли дата в периоды с `from` по `to` относительно текущего.
fn near(eval: &mut Eval<'_>, a: &[Value], unit: Unit, from: i64, to: i64) -> Cell {
    let Some(day) = day_of(a.at(0))? else {
        return Ok(Value::Null);
    };
    let first = first_day(eval, &[], 0)?;
    let current = start(unit, today(eval), first);
    let low = add(unit, current, from).ok_or_else(out_of_range)?;
    let high = add(unit, current, to + 1).ok_or_else(out_of_range)?;
    Ok(Value::Logical((low..high).contains(&day)))
}

/// Попадает ли момент в часы, минуты или секунды с `from` по `to` от текущих.
fn close(eval: &mut Eval<'_>, a: &[Value], unit: i64, from: i64, to: i64) -> Cell {
    let (now, offset) = eval.host.now();
    let ticks = match a.at(0) {
        Value::Null => return Ok(Value::Null),
        Value::Date(day) => start_of(*day),
        Value::DateTime(ticks) => *ticks,
        value => match switched(value, offset)? {
            Value::DateTimeZone(ticks, _) => ticks,
            _ => return Ok(Value::Null),
        },
    };
    let far = ticks.div_euclid(unit) - now.div_euclid(unit);
    Ok(Value::Logical((from..=to).contains(&far)))
}

fn zone(a: &[Value], at: usize) -> Result<i32, Fault> {
    let offset = a.number(at)? * 60.0 + a.number_or(at + 1, 0.0)?;
    if offset.abs() > 14.0 * 60.0 {
        return Err(out_of_range());
    }
    Ok(offset as i32)
}

fn zoned(value: &Value) -> Result<Option<(i64, i32)>, Fault> {
    match value {
        Value::Null => Ok(None),
        Value::DateTimeZone(ticks, offset) => Ok(Some((*ticks, *offset))),
        other => Err(super::wrong_type(other, "datetimezone")),
    }
}

fn switched(value: &Value, offset: i32) -> Cell {
    Ok(zoned(value)?.map_or(Value::Null, |(ticks, old)| {
        let shift = i64::from(offset - old) * TICKS_PER_MINUTE;
        Value::DateTimeZone(ticks + shift, offset)
    }))
}

fn utc_now(eval: &Eval<'_>) -> Value {
    let (now, offset) = eval.host.now();
    Value::DateTimeZone(now - i64::from(offset) * TICKS_PER_MINUTE, 0)
}

fn record(parts: &[(&str, f64)]) -> Cell {
    let fields = parts
        .iter()
        .map(|(name, value)| ((*name).into(), Ok(Value::Number(*value))))
        .collect();
    Ok(Value::Record(Record::new(fields)?))
}

fn date_parts(day: i32) -> Vec<(&'static str, f64)> {
    let (year, month, date) = civil(day);
    vec![
        ("Year", f64::from(year)),
        ("Month", f64::from(month)),
        ("Day", f64::from(date)),
    ]
}

fn time_parts(time: i64) -> Vec<(&'static str, f64)> {
    let (hour, minute, ..) = moment::split_time(time);
    vec![
        ("Hour", f64::from(hour)),
        ("Minute", f64::from(minute)),
        (
            "Second",
            (time % TICKS_PER_MINUTE) as f64 / TICKS_PER_SECOND as f64,
        ),
    ]
}

fn moment_record(_: &mut Eval<'_>, a: &[Value]) -> Cell {
    let Some(day) = day_of(a.at(0))? else {
        return Ok(Value::Null);
    };
    let mut parts = date_parts(day);
    parts.extend(time_parts(time_of(a.at(0))?.unwrap_or(0)));
    if let Value::DateTimeZone(_, offset) = a.at(0) {
        parts.push(("ZoneHours", f64::from(offset / 60)));
        parts.push(("ZoneMinutes", f64::from(offset % 60)));
    }
    record(&parts)
}

/// Второй аргумент — шаблон, регион или запись `[Format, Culture]`.
fn to_text(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    let mut culture = a.culture(2, eval)?;
    let mut pattern = None;
    match a.at(1) {
        Value::Text(text) => pattern = Some(text.to_string()),
        options @ Value::Record(_) => {
            if let Some(Value::Text(tag)) = option(options, "Culture")? {
                culture = Culture::find(tag)?;
            }
            if let Some(Value::Text(text)) = option(options, "Format")? {
                pattern = Some(text.to_string());
            }
        }
        _ => {}
    }
    let found = match a.at(0) {
        Value::Date(day) => Moment {
            day: Some(*day),
            ..Moment::default()
        },
        Value::Time(ticks) => Moment {
            time: Some(*ticks),
            day: Some(0),
            offset: None,
        },
        Value::DateTime(ticks) => split(*ticks, None),
        Value::DateTimeZone(ticks, offset) => split(*ticks, Some(*offset)),
        other => return Err(super::wrong_type(other, "date")),
    };
    let Some(pattern) = pattern.filter(|own| !own.is_empty()) else {
        return super::convert::to_text(a.at(0), culture).map(Value::text);
    };
    time_text::format(found, &pattern, culture)
        .map(Value::text)
        .ok_or_else(|| {
            Fault::expression(
                format!("формат даты {pattern} не подходит"),
                format!("the date format {pattern} is invalid"),
            )
        })
}
