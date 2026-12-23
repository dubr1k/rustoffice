//! Дата и время.

use std::collections::BTreeSet;

use super::Row;
use crate::coerce;
use crate::datetime::{self, Date, MAX_SERIAL, OFFSET_1904};
use crate::eval::Call;
use crate::value::{ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("DATE", "sss", |c| {
        let (mut year, month, day) = (c.integer(0)?, c.integer(1)?, c.integer(2)?);
        if (0..1900).contains(&year) {
            year += 1900;
        }
        let serial = datetime::compose(year, month, day).ok_or(ErrorKind::Num)?;
        Ok(stored(c, serial))
    }),
    ("TIME", "sss", |c| {
        let (hours, minutes, seconds) = (c.integer(0)?, c.integer(1)?, c.integer(2)?);
        let total = hours * 3600 + minutes * 60 + seconds;
        if total < 0 || [hours, minutes, seconds].iter().any(|part| *part > 32_767) {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number((total % 86_400) as f64 / 86_400.0))
    }),
    ("TODAY", "", |c| {
        let today = c.evaluator.book.environment.now.floor();
        Ok(stored(c, today))
    }),
    ("NOW", "", |c| {
        let now = c.evaluator.book.environment.now;
        Ok(stored(c, now))
    }),
    ("DATEVALUE", "s", |c| {
        let text = text_only(c)?;
        let language = c.language();
        let book = &c.evaluator.book;
        if book.environment.platform.russian_mac(language) {
            let serial =
                datetime::mac::russian_serial(&text, book.environment.now, book.settings.date_1904)
                    .ok_or(ErrorKind::Value)?;
            return Ok(Value::number(serial.floor()));
        }
        let year = datetime::from_serial(book.environment.now).map(|today| today.year);
        let serial = datetime::parse_in_year(&text, language, year).ok_or(ErrorKind::Value)?;
        Ok(stored(c, serial.floor()))
    }),
    ("TIMEVALUE", "s", |c| {
        let text = text_only(c)?;
        let serial = datetime::parse(&text, c.language()).ok_or(ErrorKind::Value)?;
        Ok(Value::number(serial.fract()))
    }),
    ("YEAR", "s", |c| {
        Ok(Value::number(f64::from(date(c, 0)?.year)))
    }),
    ("MONTH", "s", |c| {
        Ok(Value::number(f64::from(date(c, 0)?.month)))
    }),
    ("DAY", "s", |c| {
        Ok(Value::number(f64::from(date(c, 0)?.day)))
    }),
    ("HOUR", "s", |c| {
        Ok(Value::number(f64::from(
            datetime::split_time(serial(c, 0)?).0,
        )))
    }),
    ("MINUTE", "s", |c| {
        Ok(Value::number(f64::from(
            datetime::split_time(serial(c, 0)?).1,
        )))
    }),
    ("SECOND", "s", |c| {
        let seconds = (serial(c, 0)?.fract() * 86_400.0).round() as u64 % 60;
        Ok(Value::number(seconds as f64))
    }),
    ("WEEKDAY", "ss?", weekday),
    ("WEEKNUM", "ss?", |c| {
        let serial = serial(c, 0)?.floor();
        let first = match c.integer_or(1, 1)? {
            1 | 17 => 0,
            2 | 11 => 1,
            kind @ 12..=16 => kind as u32 - 10,
            21 => return Ok(Value::number(iso_week(serial)?)),
            _ => return Err(ErrorKind::Num),
        };
        let year = datetime::from_serial(serial).ok_or(ErrorKind::Num)?.year;
        let january = datetime::compose(i64::from(year), 1, 1).ok_or(ErrorKind::Num)?;
        let shift = (datetime::weekday(january) + 7 - first) % 7;
        Ok(Value::number(
            ((serial - january + f64::from(shift)) / 7.0).floor() + 1.0,
        ))
    }),
    ("ISOWEEKNUM", "s", |c| {
        Ok(Value::number(iso_week(serial(c, 0)?.floor())?))
    }),
    ("EDATE", "ss", |c| {
        let start = serial(c, 0)?;
        let months = c.integer(1)?;
        Ok(stored(c, shift_months(start, months)?))
    }),
    ("EOMONTH", "ss", |c| {
        let date = date(c, 0)?;
        let months = c.integer(1)?;
        let next = datetime::compose(i64::from(date.year), i64::from(date.month) + months + 1, 1);
        let last = next.ok_or(ErrorKind::Num)? - 1.0;
        if last < 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(stored(c, last))
    }),
    ("DAYS", "ss", |c| {
        Ok(Value::number(
            serial_or_text(c, 0)?.floor() - serial_or_text(c, 1)?.floor(),
        ))
    }),
    ("DAYS360", "sss?", |c| {
        let (start, end) = (date(c, 0)?, date(c, 1)?);
        let european = c.bool_or(2, false)?;
        Ok(Value::number(days_360(start, end, european)))
    }),
    ("DATEDIF", "sss", date_difference),
    ("YEARFRAC", "sss?", |c| {
        let (a, b) = (serial(c, 0)?.floor(), serial(c, 1)?.floor());
        let basis = c.integer_or(2, 0)?;
        Ok(Value::number(year_fraction(a.min(b), a.max(b), basis)?))
    }),
    ("NETWORKDAYS", "ssr?", |c| {
        let weekend = [true, false, false, false, false, false, true];
        working_days(c, weekend, 2)
    }),
    ("NETWORKDAYS.INTL", "sss?r?", |c| {
        let weekend = weekend(c, 2)?;
        working_days(c, weekend, 3)
    }),
    ("WORKDAY", "ssr?", |c| {
        let weekend = [true, false, false, false, false, false, true];
        working_day(c, weekend, 2)
    }),
    ("WORKDAY.INTL", "sss?r?", |c| {
        let weekend = weekend(c, 2)?;
        working_day(c, weekend, 3)
    }),
];

/// Переводит внутреннюю дату 1900 года в систему книги.
fn stored(call: &Call<'_, '_>, serial: f64) -> Value {
    if call.evaluator.book.settings.date_1904 {
        Value::number(serial - OFFSET_1904)
    } else {
        Value::number(serial)
    }
}

/// Дата аргумента в системе 1900 года.
pub(super) fn serial(call: &mut Call<'_, '_>, index: usize) -> Result<f64, ErrorKind> {
    let mut value = call.number(index)?;
    if call.evaluator.book.settings.date_1904 {
        value += OFFSET_1904;
    }
    if (0.0..MAX_SERIAL + 1.0).contains(&value) {
        Ok(value)
    } else {
        Err(ErrorKind::Num)
    }
}

fn serial_or_text(call: &mut Call<'_, '_>, index: usize) -> Result<f64, ErrorKind> {
    serial(call, index)
}

pub(super) fn date(call: &mut Call<'_, '_>, index: usize) -> Result<Date, ErrorKind> {
    datetime::from_serial(serial(call, index)?).ok_or(ErrorKind::Num)
}

fn text_only(call: &mut Call<'_, '_>) -> Result<std::sync::Arc<str>, ErrorKind> {
    match call.value(0) {
        Value::Text(text) => Ok(text),
        Value::Error(kind) => Err(kind),
        _ => Err(ErrorKind::Value),
    }
}

fn weekday(call: &mut Call<'_, '_>) -> Output {
    let day = datetime::weekday(serial(call, 0)?);
    let number = match call.integer_or(1, 1)? {
        1 | 17 => day + 1,
        2 | 11 => (day + 6) % 7 + 1,
        3 => (day + 6) % 7,
        kind @ 12..=16 => (day + 7 - (kind as u32 - 10)) % 7 + 1,
        _ => return Err(ErrorKind::Num),
    };
    Ok(Value::number(f64::from(number)))
}

/// Неделя по ISO 8601 содержит четверг своего года.
fn iso_week(serial: f64) -> Result<f64, ErrorKind> {
    let monday_based = f64::from((datetime::weekday(serial) + 6) % 7);
    let thursday = serial - monday_based + 3.0;
    let year = datetime::from_serial(thursday).ok_or(ErrorKind::Num)?.year;
    let january = datetime::compose(i64::from(year), 1, 1).ok_or(ErrorKind::Num)?;
    Ok(((thursday - january) / 7.0).floor() + 1.0)
}

pub(super) fn shift_months(serial: f64, months: i64) -> Result<f64, ErrorKind> {
    let date = datetime::from_serial(serial).ok_or(ErrorKind::Num)?;
    let moved = datetime::add_months(date, months).ok_or(ErrorKind::Num)?;
    Ok(datetime::to_serial(moved))
}

/// Разница по календарю из 360 дней.
pub(super) fn days_360(start: Date, end: Date, european: bool) -> f64 {
    let last = |date: Date| date.day == datetime::days_in_month(date.year, date.month);
    let (mut from, mut to) = (start.day, end.day);
    if european {
        from = from.min(30);
        to = to.min(30);
    } else {
        if from == 31 || (start.month == 2 && last(start)) {
            from = 30;
        }
        if to == 31 && from == 30 {
            to = 30;
        }
    }
    f64::from((end.year - start.year) * 360)
        + (f64::from(end.month) - f64::from(start.month)) * 30.0
        + f64::from(to)
        - f64::from(from)
}

/// Доля года между датами по базису 0–4. Первая дата не позже второй.
pub(super) fn year_fraction(start: f64, end: f64, basis: i64) -> Result<f64, ErrorKind> {
    let a = datetime::from_serial(start).ok_or(ErrorKind::Num)?;
    let b = datetime::from_serial(end).ok_or(ErrorKind::Num)?;
    let days = end - start;
    Ok(match basis {
        0 => {
            let last_february =
                |date: Date| date.month == 2 && date.day == datetime::days_in_month(date.year, 2);
            let (mut from, mut to) = (a.day, b.day);
            if last_february(a) && last_february(b) {
                to = 30;
            }
            if last_february(a) {
                from = 30;
            }
            if to == 31 && from >= 30 {
                to = 30;
            }
            from = from.min(30);
            let months =
                f64::from((b.year - a.year) * 12) + f64::from(b.month) - f64::from(a.month);
            (months * 30.0 + f64::from(to) - f64::from(from)) / 360.0
        }
        1 => {
            if days == 0.0 {
                return Ok(0.0);
            }
            let within_year =
                a.year == b.year || (b.year == a.year + 1 && (b.month, b.day) <= (a.month, a.day));
            let length = if within_year {
                // 366, если в отрезок попадает 29 февраля.
                let leap = if a.year == b.year {
                    datetime::is_leap(a.year)
                } else {
                    (datetime::is_leap(a.year) && (a.month, a.day) <= (2, 29))
                        || (datetime::is_leap(b.year) && (b.month, b.day) >= (2, 29))
                };
                if leap { 366.0 } else { 365.0 }
            } else {
                let years = f64::from(b.year - a.year) + 1.0;
                let total: f64 = (a.year..=b.year)
                    .map(|year| {
                        if datetime::is_leap(year) {
                            366.0
                        } else {
                            365.0
                        }
                    })
                    .sum();
                total / years
            };
            days / length
        }
        2 => days / 360.0,
        3 => days / 365.0,
        4 => days_360(a, b, true) / 360.0,
        _ => return Err(ErrorKind::Num),
    })
}

fn date_difference(call: &mut Call<'_, '_>) -> Output {
    let (from, to) = (serial(call, 0)?.floor(), serial(call, 1)?.floor());
    if from > to {
        return Err(ErrorKind::Num);
    }
    let (a, b) = (date(call, 0)?, date(call, 1)?);
    let unit = call.text(2)?.to_lowercase();
    let mut months = i64::from(b.year - a.year) * 12 + i64::from(b.month) - i64::from(a.month);
    if b.day < a.day {
        months -= 1;
    }
    Ok(Value::number(match unit.as_str() {
        "y" => (months / 12) as f64,
        "m" => months as f64,
        "d" => to - from,
        "ym" => (months % 12) as f64,
        "md" => {
            if b.day >= a.day {
                f64::from(b.day - a.day)
            } else {
                // Excel отсчитывает от того же числа предыдущего месяца.
                let start =
                    datetime::compose(i64::from(b.year), i64::from(b.month) - 1, i64::from(a.day))
                        .ok_or(ErrorKind::Num)?;
                to - start
            }
        }
        "yd" => {
            let mut start =
                datetime::compose(i64::from(b.year), i64::from(a.month), i64::from(a.day))
                    .ok_or(ErrorKind::Num)?;
            if start > to {
                start =
                    datetime::compose(i64::from(b.year) - 1, i64::from(a.month), i64::from(a.day))
                        .ok_or(ErrorKind::Num)?;
            }
            to - start
        }
        _ => return Err(ErrorKind::Num),
    }))
}

/// Выходные дни недели, начиная с воскресенья.
type Weekend = [bool; 7];

fn weekend(call: &mut Call<'_, '_>, index: usize) -> Result<Weekend, ErrorKind> {
    let mut days = [false; 7];
    if call.is_missing(index) {
        return Ok([true, false, false, false, false, false, true]);
    }
    if let Value::Text(mask) = call.value(index) {
        // Маска начинается с понедельника.
        if mask.len() != 7 || !mask.bytes().all(|b| matches!(b, b'0' | b'1')) || &*mask == "1111111"
        {
            return Err(ErrorKind::Value);
        }
        for (position, flag) in mask.bytes().enumerate() {
            days[(position + 1) % 7] = flag == b'1';
        }
        return Ok(days);
    }
    match call.integer(index)? {
        kind @ 1..=7 => {
            // 1 — суббота и воскресенье, 2 — воскресенье и понедельник.
            days[(kind as usize + 5) % 7] = true;
            days[(kind as usize + 6) % 7] = true;
        }
        kind @ 11..=17 => days[kind as usize - 11] = true,
        _ => return Err(ErrorKind::Num),
    }
    Ok(days)
}

fn holidays(call: &mut Call<'_, '_>, index: usize) -> Result<BTreeSet<i64>, ErrorKind> {
    let mut days = BTreeSet::new();
    if call.is_missing(index) {
        return Ok(days);
    }
    let shift = if call.evaluator.book.settings.date_1904 {
        OFFSET_1904
    } else {
        0.0
    };
    let language = call.language();
    call.visit(index, |value, _| {
        if !value.is_blank() {
            days.insert((coerce::to_number(value, language)? + shift).floor() as i64);
        }
        Ok(())
    })?;
    Ok(days)
}

fn is_working(day: i64, weekend: Weekend, holidays: &BTreeSet<i64>) -> bool {
    !weekend[datetime::weekday(day as f64) as usize] && !holidays.contains(&day)
}

fn working_days(call: &mut Call<'_, '_>, weekend: Weekend, index: usize) -> Output {
    let (from, to) = (
        serial(call, 0)?.floor() as i64,
        serial(call, 1)?.floor() as i64,
    );
    let holidays = holidays(call, index)?;
    let (low, high) = (from.min(to), from.max(to));
    let weeks = (high - low + 1) / 7;
    let per_week = weekend.iter().filter(|flag| !**flag).count() as i64;
    let tail = (low + weeks * 7..=high)
        .filter(|day| !weekend[datetime::weekday(*day as f64) as usize])
        .count() as i64;
    let free = holidays
        .range(low..=high)
        .filter(|day| !weekend[datetime::weekday(**day as f64) as usize])
        .count() as i64;
    let total = weeks * per_week + tail - free;
    Ok(Value::number(if from <= to { total } else { -total } as f64))
}

fn working_day(call: &mut Call<'_, '_>, weekend: Weekend, index: usize) -> Output {
    let mut day = serial(call, 0)?.floor() as i64;
    let mut rest = call.integer(1)?;
    let holidays = holidays(call, index)?;
    let step = rest.signum();
    while rest != 0 {
        day += step;
        if !(0..=MAX_SERIAL as i64).contains(&day) {
            return Err(ErrorKind::Num);
        }
        if is_working(day, weekend, &holidays) {
            rest -= step;
        }
    }
    Ok(stored(call, day as f64))
}
