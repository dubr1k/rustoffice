use ro_calc::datetime::{self, Date};
use ro_calc::numeric;

use super::{Arguments, Function, blank, number, plain};
use crate::eval::{Eval, Node, Out};
use crate::fault::Fault;
use crate::scalar::Scalar;

macro_rules! part {
    ($name:literal, $of:expr) => {
        plain($name, 1, 1, |eval, a| {
            let of: fn(f64) -> Option<f64> = $of;
            match moment(eval, a, 0)? {
                Some(serial) => number(of(serial).ok_or_else(out_of_range)?),
                None => blank(),
            }
        })
    };
}

pub(super) static TABLE: &[Function] = &[
    plain("DATE", 3, 3, |eval, a| {
        let part = |own: f64| own.trunc() as i64;
        let year = part(a.number_or(0, eval, 0.0)?);
        let month = part(a.number_or(1, eval, 0.0)?);
        let day = part(a.number_or(2, eval, 0.0)?);
        let year = if (0..1900).contains(&year) {
            year + 1900
        } else {
            year
        };
        let serial = datetime::compose(year, month, day).ok_or_else(out_of_range)?;
        Ok(Scalar::Date(serial).into())
    }),
    plain("DATEDIFF", 3, 3, |eval, a| {
        let (Some(from), Some(to)) = (moment(eval, a, 0)?, moment(eval, a, 1)?) else {
            return blank();
        };
        let (Some(x), Some(y)) = (datetime::from_serial(from), datetime::from_serial(to)) else {
            return Err(out_of_range());
        };
        let months = |own: Date| f64::from(own.year * 12 + own.month as i32);
        let quarters = |own: Date| f64::from(own.year * 4 + (own.month as i32 - 1) / 3);
        let steps = |scale: f64| {
            let snap = |own: f64| (own * scale + 1e-6).floor();
            snap(to) - snap(from)
        };
        // Считаются пересечённые границы периодов.
        number(match a.word(2) {
            Some("DAY") => to.floor() - from.floor(),
            Some("WEEK") => {
                ((to.floor() - 1.0) / 7.0).floor() - ((from.floor() - 1.0) / 7.0).floor()
            }
            Some("MONTH") => months(y) - months(x),
            Some("QUARTER") => quarters(y) - quarters(x),
            Some("YEAR") => f64::from(y.year - x.year),
            Some("HOUR") => steps(24.0),
            Some("MINUTE") => steps(1_440.0),
            Some("SECOND") => steps(86_400.0),
            _ => {
                return Err(Fault::new(
                    "период DATEDIFF задаётся словом DAY, MONTH, YEAR и подобными",
                    "the interval of DATEDIFF must be DAY, MONTH, YEAR and so on",
                ));
            }
        })
    }),
    plain("DATEVALUE", 1, 1, |eval, a| {
        let text = a.name(0, eval)?;
        let serial = datetime::parse(&text, eval.data.language).ok_or_else(|| {
            Fault::new(
                format!("не удалось прочитать дату: {text}"),
                format!("cannot convert '{text}' to a date"),
            )
        })?;
        Ok(Scalar::Date(serial.floor()).into())
    }),
    part!("DAY", |own| datetime::from_serial(own)
        .map(|own| f64::from(own.day))),
    plain("EDATE", 2, 2, |eval, a| shifted(eval, a, false)),
    plain("EOMONTH", 2, 2, |eval, a| shifted(eval, a, true)),
    part!("HOUR", |own| Some(f64::from(datetime::split_time(own).0))),
    part!("MINUTE", |own| Some(f64::from(datetime::split_time(own).1))),
    part!("MONTH", |own| {
        datetime::from_serial(own).map(|own| f64::from(own.month))
    }),
    plain("NETWORKDAYS", 2, 4, |eval, a| {
        let (Some(from), Some(to)) = (moment(eval, a, 0)?, moment(eval, a, 1)?) else {
            return blank();
        };
        let free: Vec<i64> = match a.node(3) {
            Some(node) => {
                let rel = eval.table(node)?;
                (0..rel.len())
                    .filter_map(|at| rel.cell(eval.data, at, 0).number().ok().flatten())
                    .map(|own| own.floor() as i64)
                    .collect()
            }
            None => Vec::new(),
        };
        let kind = a.number_or(2, eval, 1.0)? as u32;
        let is_weekend = |day: i64| {
            // 1 — понедельник.
            let day = (day + 5).rem_euclid(7) as u32 + 1;
            match kind {
                1 => day >= 6,
                2 => day == 7 || day == 1,
                3..=7 => day == kind - 2 || day == kind - 1,
                11 => day == 7,
                12..=17 => day == kind - 11,
                _ => false,
            }
        };
        let (low, high) = (from.min(to).floor() as i64, from.max(to).floor() as i64);
        eval.spend((high - low) as usize)?;
        let count = (low..=high)
            .filter(|day| !is_weekend(*day) && !free.contains(day))
            .count() as f64;
        number(if from <= to { count } else { -count })
    }),
    plain(
        "NOW",
        0,
        0,
        |eval, _| Ok(Scalar::Date(eval.data.now).into()),
    ),
    part!("QUARTER", |own| {
        datetime::from_serial(own).map(|own| f64::from((own.month - 1) / 3 + 1))
    }),
    part!("SECOND", |own| Some(f64::from(datetime::split_time(own).2))),
    plain("TIME", 3, 3, |eval, a| {
        let total = a.number_or(0, eval, 0.0)? * 3_600.0
            + a.number_or(1, eval, 0.0)? * 60.0
            + a.number_or(2, eval, 0.0)?;
        Ok(Scalar::Date((total / 86_400.0).rem_euclid(1.0)).into())
    }),
    plain("TIMEVALUE", 1, 1, |eval, a| {
        let text = a.name(0, eval)?;
        let part = datetime::parse_time(&text).ok_or_else(out_of_range)?;
        Ok(Scalar::Date(part).into())
    }),
    plain("TODAY", 0, 0, |eval, _| {
        Ok(Scalar::Date(eval.data.now.floor()).into())
    }),
    plain("UTCNOW", 0, 0, |eval, _| {
        Ok(Scalar::Date(eval.data.now).into())
    }),
    plain("UTCTODAY", 0, 0, |eval, _| {
        Ok(Scalar::Date(eval.data.now.floor()).into())
    }),
    plain("WEEKDAY", 1, 2, |eval, a| {
        let Some(serial) = moment(eval, a, 0)? else {
            return blank();
        };
        // 0 — понедельник.
        let day = (serial.floor() as i64 + 5).rem_euclid(7);
        number(match a.number_or(1, eval, 1.0)? as i64 {
            2 => day + 1,
            3 => day,
            kind @ 11..=17 => (day - (kind - 11)).rem_euclid(7) + 1,
            _ => (day + 1) % 7 + 1,
        } as f64)
    }),
    plain("WEEKNUM", 1, 2, |eval, a| {
        let Some(serial) = moment(eval, a, 0)? else {
            return blank();
        };
        let serial = serial.floor();
        let date = datetime::from_serial(serial).ok_or_else(out_of_range)?;
        let monday = |own: f64| (own as i64 + 5).rem_euclid(7);
        let kind = a.number_or(1, eval, 1.0)? as i64;
        if kind == 21 {
            // Неделя ISO 8601 принадлежит году своего четверга.
            let thursday = serial - monday(serial) as f64 + 3.0;
            let year = datetime::from_serial(thursday).ok_or_else(out_of_range)?;
            let start = first_of_year(year);
            return number(((thursday - start) / 7.0).floor() + 1.0);
        }
        let shift = match kind {
            2 | 11 => 0,
            12..=17 => kind - 11,
            _ => 6,
        };
        let start = first_of_year(date);
        let offset = (monday(start) - shift).rem_euclid(7) as f64;
        number(((serial - start + offset) / 7.0).floor() + 1.0)
    }),
    part!("YEAR", |own| datetime::from_serial(own)
        .map(|own| f64::from(own.year))),
    plain("YEARFRAC", 2, 3, |eval, a| {
        let (Some(from), Some(to)) = (moment(eval, a, 0)?, moment(eval, a, 1)?) else {
            return blank();
        };
        let (low, high) = (from.min(to).floor(), from.max(to).floor());
        number(match a.number_or(2, eval, 0.0)? as i64 {
            1 => {
                let (Some(x), Some(y)) = (datetime::from_serial(low), datetime::from_serial(high))
                else {
                    return Err(out_of_range());
                };
                let years = y.year - x.year + 1;
                let days = first_of_year(Date {
                    year: y.year + 1,
                    ..y
                }) - first_of_year(x);
                (high - low) / (days / f64::from(years))
            }
            2 => (high - low) / 360.0,
            3 => (high - low) / 365.0,
            basis => {
                let (Some(x), Some(y)) = (datetime::from_serial(low), datetime::from_serial(high))
                else {
                    return Err(out_of_range());
                };
                let (mut a, mut b) = (x.day, y.day);
                if basis == 4 {
                    a = a.min(30);
                    b = b.min(30);
                } else {
                    a = a.min(30);
                    if b == 31 && a == 30 {
                        b = 30;
                    }
                }
                let days = (y.year - x.year) * 360
                    + (y.month as i32 - x.month as i32) * 30
                    + (b as i32 - a as i32);
                f64::from(days) / 360.0
            }
        })
    }),
];

fn first_of_year(date: Date) -> f64 {
    datetime::to_serial(Date {
        month: 1,
        day: 1,
        ..date
    })
}

fn out_of_range() -> Fault {
    Fault::new(
        "дата выходит за пределы календаря",
        "the date is out of range",
    )
}

/// Дата, число или текст с датой.
fn moment(eval: &mut Eval<'_>, a: &[Option<Node>], at: usize) -> Result<Option<f64>, Fault> {
    match a.value(at, eval)? {
        Scalar::Text(text) => datetime::parse(&text, eval.data.language)
            .map(Some)
            .ok_or_else(|| {
                Fault::new(
                    format!("не удалось прочитать дату: {text}"),
                    format!("cannot convert '{text}' to a date"),
                )
            }),
        other => other.number(),
    }
}

fn shifted(eval: &mut Eval<'_>, a: &[Option<Node>], to_end: bool) -> Out {
    let Some(serial) = moment(eval, a, 0)? else {
        return blank();
    };
    let months = numeric::round(a.number_or(1, eval, 0.0)?, 0) as i64;
    let date = datetime::from_serial(serial).ok_or_else(out_of_range)?;
    let mut date = datetime::add_months(date, months).ok_or_else(out_of_range)?;
    if to_end {
        date.day = datetime::days_in_month(date.year, date.month);
    }
    Ok(Scalar::Date(datetime::to_serial(date)).into())
}
