//! Операции со временем: период с начала года, прошлый год, сдвиги.
//!
//! Функции работают со столбцом дат календаря и возвращают таблицу дат,
//! которые в нём есть. CALCULATE превращает её в отбор.

use std::collections::BTreeSet;
use std::rc::Rc;

use ro_calc::datetime::{self, Date};

use super::{Arguments, Function, plain, table};
use crate::dataset::Place;
use crate::eval::{Eval, Header, Node, Out, Rel};
use crate::fault::Fault;
use crate::scalar::Scalar;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Unit {
    Day,
    Month,
    Quarter,
    Year,
}

macro_rules! neighbour {
    ($name:literal, $unit:ident, $step:literal) => {
        table($name, 1, 2, |eval, a| {
            let dates = Dates::read(eval, a)?;
            let edge = if $step < 0 {
                dates.first()
            } else {
                dates.last()
            };
            let Some(edge) = edge else {
                return Ok(dates.answer([]));
            };
            let start = period_start(Unit::$unit, edge);
            let from = shift(Unit::$unit, start, $step);
            let to = shift(Unit::$unit, from, 1);
            Ok(dates.between(from, to - 1))
        })
    };
}

macro_rules! to_date {
    ($dates:literal, $total:literal, $unit:ident) => {
        [
            table($dates, 1, 2, |eval, a| {
                let dates = Dates::read(eval, a)?;
                Ok(running(&dates, Unit::$unit, year_end(eval, a, 1)?))
            }),
            plain($total, 2, 4, |eval, a| {
                let dates = Dates::read(eval, &a[1..])?;
                // Третий аргумент — отбор или текст с концом года.
                let end = match (a.node(2), a.node(3)) {
                    (_, Some(_)) => year_end(eval, a, 3)?,
                    (Some(Node::Value(Scalar::Text(_))), None) => year_end(eval, a, 2)?,
                    _ => (12, 31),
                };
                let period = running(&dates, Unit::$unit, end);
                let filter = a
                    .node(2)
                    .filter(|own| !matches!(own, Node::Value(Scalar::Text(_))));
                over(eval, a.need(0)?, period, filter)
            }),
        ]
    };
}

macro_rules! edge {
    ($name:literal, $unit:ident, $is_end:literal) => {
        table($name, 1, 2, |eval, a| {
            let dates = Dates::read(eval, a)?;
            let edge = if $is_end { dates.last() } else { dates.first() };
            let Some(edge) = edge else {
                return Ok(dates.answer([]));
            };
            let start = period_start(Unit::$unit, edge);
            let end = shift(Unit::$unit, start, 1) - 1;
            let found = if $is_end {
                dates.known.range(start..=end).next_back()
            } else {
                dates.known.range(start..=end).next()
            };
            Ok(dates.answer(found.copied()))
        })
    };
}

/// Остаток на начало или конец периода.
macro_rules! balance {
    ($name:literal, $unit:ident, $is_opening:literal) => {
        plain($name, 2, 4, |eval, a| {
            let dates = Dates::read(eval, &a[1..])?;
            let edge = if $is_opening {
                dates.first()
            } else {
                dates.last()
            };
            let day = edge.and_then(|edge| {
                let start = period_start(Unit::$unit, edge);
                let end = if $is_opening {
                    start - 1
                } else {
                    shift(Unit::$unit, start, 1) - 1
                };
                dates.known.range(..=end).next_back().copied()
            });
            let period = dates.answer(day);
            over(eval, a.need(0)?, period, a.node(2))
        })
    };
}

const YTD: [Function; 2] = to_date!("DATESYTD", "TOTALYTD", Year);
const QTD: [Function; 2] = to_date!("DATESQTD", "TOTALQTD", Quarter);
const MTD: [Function; 2] = to_date!("DATESMTD", "TOTALMTD", Month);

const fn copied(own: &Function) -> Function {
    Function {
        name: own.name,
        least: own.least,
        most: own.most,
        is_table: own.is_table,
        call: own.call,
    }
}

pub(super) static TABLE: &[Function] = &[
    copied(&YTD[0]),
    copied(&YTD[1]),
    copied(&QTD[0]),
    copied(&QTD[1]),
    copied(&MTD[0]),
    copied(&MTD[1]),
    table("CALENDAR", 2, 2, |eval, a| {
        let first = a.number_or(0, eval, 0.0)?.floor() as i32;
        let last = a.number_or(1, eval, 0.0)?.floor() as i32;
        calendar(eval, first, last)
    }),
    table("CALENDARAUTO", 0, 1, |eval, a| {
        // Полные годы, которые покрывают все даты модели.
        let end = a.number_or(0, eval, 12.0)?.clamp(1.0, 12.0) as u32;
        let mut days: Option<(i32, i32)> = None;
        for own in eval.data.tables.iter().flat_map(|own| &own.columns) {
            for value in &own.values {
                if let Scalar::Date(serial) = value {
                    let day = serial.floor() as i32;
                    let (low, high) = days.unwrap_or((day, day));
                    days = Some((low.min(day), high.max(day)));
                }
            }
        }
        let Some((low, high)) = days else {
            return Err(Fault::new(
                "в модели нет столбцов с датами",
                "the model has no columns with dates",
            ));
        };
        let limit = (end, 31);
        let first = year_start(low, limit);
        let last = shift(Unit::Year, year_start(high, limit), 1) - 1;
        calendar(eval, first, last)
    }),
    balance!("CLOSINGBALANCEMONTH", Month, false),
    balance!("CLOSINGBALANCEQUARTER", Quarter, false),
    balance!("CLOSINGBALANCEYEAR", Year, false),
    table("DATEADD", 3, 3, |eval, a| {
        let dates = Dates::read(eval, a)?;
        let count = a.number_or(1, eval, 0.0)? as i32;
        let unit = unit(a, 2)?;
        Ok(dates.shifted(unit, count))
    }),
    table("DATESBETWEEN", 3, 3, |eval, a| {
        let dates = Dates::read(eval, a)?;
        let first = a
            .number(1, eval)?
            .map_or(i32::MIN, |own| own.floor() as i32);
        let last = a
            .number(2, eval)?
            .map_or(i32::MAX, |own| own.floor() as i32);
        Ok(dates.between(first, last))
    }),
    table("DATESINPERIOD", 4, 4, |eval, a| {
        let dates = Dates::read(eval, a)?;
        let start = a.number_or(1, eval, 0.0)?.floor() as i32;
        let count = a.number_or(2, eval, 0.0)? as i32;
        let end = shift(unit(a, 3)?, start, count);
        Ok(if count >= 0 {
            dates.between(start, end - 1)
        } else {
            dates.between(end + 1, start)
        })
    }),
    edge!("ENDOFMONTH", Month, true),
    edge!("ENDOFQUARTER", Quarter, true),
    edge!("ENDOFYEAR", Year, true),
    table("FIRSTDATE", 1, 1, |eval, a| {
        let dates = Dates::read(eval, a)?;
        let first = dates.first();
        Ok(dates.answer(first))
    }),
    table("FIRSTNONBLANK", 2, 2, |eval, a| {
        Ok(non_blank(eval, a, false)?.0.into())
    }),
    plain("FIRSTNONBLANKVALUE", 2, 2, |eval, a| {
        Ok(non_blank(eval, a, false)?.1.into())
    }),
    table("LASTDATE", 1, 1, |eval, a| {
        let dates = Dates::read(eval, a)?;
        let last = dates.last();
        Ok(dates.answer(last))
    }),
    table("LASTNONBLANK", 2, 2, |eval, a| {
        Ok(non_blank(eval, a, true)?.0.into())
    }),
    plain("LASTNONBLANKVALUE", 2, 2, |eval, a| {
        Ok(non_blank(eval, a, true)?.1.into())
    }),
    neighbour!("NEXTDAY", Day, 1),
    neighbour!("NEXTMONTH", Month, 1),
    neighbour!("NEXTQUARTER", Quarter, 1),
    neighbour!("NEXTYEAR", Year, 1),
    balance!("OPENINGBALANCEMONTH", Month, true),
    balance!("OPENINGBALANCEQUARTER", Quarter, true),
    balance!("OPENINGBALANCEYEAR", Year, true),
    table("PARALLELPERIOD", 3, 3, |eval, a| {
        let dates = Dates::read(eval, a)?;
        let count = a.number_or(1, eval, 0.0)? as i32;
        let unit = unit(a, 2)?;
        let (Some(first), Some(last)) = (dates.first(), dates.last()) else {
            return Ok(dates.answer([]));
        };
        let from = shift(unit, period_start(unit, first), count);
        let to = shift(unit, period_start(unit, last), count + 1);
        Ok(dates.between(from, to - 1))
    }),
    neighbour!("PREVIOUSDAY", Day, -1),
    neighbour!("PREVIOUSMONTH", Month, -1),
    neighbour!("PREVIOUSQUARTER", Quarter, -1),
    neighbour!("PREVIOUSYEAR", Year, -1),
    table("SAMEPERIODLASTYEAR", 1, 1, |eval, a| {
        Ok(Dates::read(eval, a)?.shifted(Unit::Year, -1))
    }),
    edge!("STARTOFMONTH", Month, false),
    edge!("STARTOFQUARTER", Quarter, false),
    edge!("STARTOFYEAR", Year, false),
];

/// Даты в текущем отборе и все даты столбца.
struct Dates {
    header: Header,
    chosen: BTreeSet<i32>,
    known: BTreeSet<i32>,
}

fn day(value: &Scalar) -> Option<i32> {
    match value {
        Scalar::Date(number) | Scalar::Number(number) => Some(number.floor() as i32),
        _ => None,
    }
}

impl Dates {
    fn read(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Result<Self, Fault> {
        let node = a.need(0)?;
        let place = match node {
            Node::Column {
                place: Some(place), ..
            } => Some(*place),
            _ => None,
        };
        if let Some(place) = place {
            let values = &eval.data.column(place).values;
            let codes = eval.context.values(eval.data, place, false);
            let chosen = codes.iter().filter_map(|code| day(&values[*code as usize]));
            return Ok(Self {
                chosen: chosen.collect(),
                known: values.iter().filter_map(day).collect(),
                header: column_header(eval, place),
            });
        }
        let rel = eval.table(node)?;
        let Some(header) = rel.columns.first().filter(|_| rel.columns.len() == 1) else {
            return Err(Fault::new(
                "нужен столбец дат",
                "a column of dates is required",
            ));
        };
        let chosen: BTreeSet<i32> = (0..rel.len())
            .filter_map(|at| day(&rel.cell(eval.data, at, 0)))
            .collect();
        let known = match header.place {
            Some(place) => eval
                .data
                .column(place)
                .values
                .iter()
                .filter_map(day)
                .collect(),
            None => chosen.clone(),
        };
        Ok(Self {
            header: header.clone(),
            chosen,
            known,
        })
    }

    fn first(&self) -> Option<i32> {
        self.chosen.first().copied()
    }

    fn last(&self) -> Option<i32> {
        self.chosen.last().copied()
    }

    fn answer(&self, days: impl IntoIterator<Item = i32>) -> crate::eval::Val {
        let lines = days
            .into_iter()
            .map(|day| Rc::from([Scalar::Date(f64::from(day))]))
            .collect();
        Rel::new(vec![self.header.clone()], lines).into()
    }

    fn between(&self, first: i32, last: i32) -> crate::eval::Val {
        if first > last {
            return self.answer([]);
        }
        self.answer(self.known.range(first..=last).copied())
    }

    /// Сдвигает каждую дату. Полностью выбранный месяц переходит в полный
    /// месяц, даже если в нём другое число дней.
    fn shifted(&self, unit: Unit, count: i32) -> crate::eval::Val {
        let mut output = BTreeSet::new();
        for day in &self.chosen {
            let moved = shift(unit, *day, count);
            output.insert(moved);
            let next = datetime::from_serial(f64::from(day + 1));
            if unit != Unit::Day && next.is_some_and(|own| own.day == 1) {
                let start = period_start(Unit::Month, *day);
                let is_full = self
                    .known
                    .range(start..=*day)
                    .all(|own| self.chosen.contains(own));
                if is_full {
                    let end = shift(Unit::Month, period_start(Unit::Month, moved), 1);
                    output.extend(moved..end);
                }
            }
        }
        self.answer(output.into_iter().filter(|day| self.known.contains(day)))
    }
}

fn column_header(eval: &Eval<'_>, place: Place) -> Header {
    Header {
        table: Some(eval.data.tables[place.0].name.clone()),
        name: eval.data.column(place).name.clone(),
        place: Some(place),
    }
}

fn unit(a: &[Option<Node>], at: usize) -> Result<Unit, Fault> {
    match a.word(at) {
        Some("DAY") => Ok(Unit::Day),
        Some("MONTH") => Ok(Unit::Month),
        Some("QUARTER") => Ok(Unit::Quarter),
        Some("YEAR") => Ok(Unit::Year),
        _ => Err(Fault::new(
            "период задаётся словом DAY, MONTH, QUARTER или YEAR",
            "the interval must be DAY, MONTH, QUARTER or YEAR",
        )),
    }
}

fn date_of(day: i32) -> Date {
    datetime::from_serial(f64::from(day)).unwrap_or(Date {
        year: 1900,
        month: 1,
        day: 1,
    })
}

fn serial_of(date: Date) -> i32 {
    datetime::to_serial(date) as i32
}

fn shift(unit: Unit, day: i32, count: i32) -> i32 {
    let months = match unit {
        Unit::Day => return day.saturating_add(count),
        Unit::Month => 1,
        Unit::Quarter => 3,
        Unit::Year => 12,
    };
    datetime::add_months(date_of(day), i64::from(count) * months).map_or(day, serial_of)
}

fn period_start(unit: Unit, day: i32) -> i32 {
    let date = date_of(day);
    let month = match unit {
        Unit::Day => return day,
        Unit::Month => date.month,
        Unit::Quarter => (date.month - 1) / 3 * 3 + 1,
        Unit::Year => 1,
    };
    serial_of(Date {
        month,
        day: 1,
        ..date
    })
}

/// Начало финансового года, который заканчивается в указанный день.
fn year_start(day: i32, (month, last): (u32, u32)) -> i32 {
    let date = date_of(day);
    let end_in = |year: i32| {
        serial_of(Date {
            year,
            month,
            day: last.min(datetime::days_in_month(year, month)),
        })
    };
    if day > end_in(date.year) {
        end_in(date.year) + 1
    } else {
        end_in(date.year - 1) + 1
    }
}

/// Конец года текстом: `6/30`, `30.06`, `2026-06-30`.
fn year_end(eval: &mut Eval<'_>, a: &[Option<Node>], at: usize) -> Result<(u32, u32), Fault> {
    let Some(node) = a.node(at) else {
        return Ok((12, 31));
    };
    let value = eval.value(node)?;
    if let Scalar::Date(serial) = value {
        let date = date_of(serial as i32);
        return Ok((date.month, date.day));
    }
    let text = value.string();
    let parts: Vec<u32> = text
        .split(|letter: char| !letter.is_ascii_digit())
        .filter_map(|part| part.parse().ok())
        .filter(|part| *part <= 31)
        .collect();
    let found = match parts[..] {
        [a, b] if text.contains('.') => Some((b, a)),
        [a, b] if a > 12 => Some((b, a)),
        [a, b] => Some((a, b)),
        _ => None,
    };
    found
        .filter(|(month, day)| (1..=12).contains(month) && (1..=31).contains(day))
        .ok_or_else(|| {
            Fault::new(
                format!("не удалось прочитать конец года: {text}"),
                format!("cannot read the year end date: {text}"),
            )
        })
}

/// Даты от начала периода до последней выбранной.
fn running(dates: &Dates, unit: Unit, end: (u32, u32)) -> crate::eval::Val {
    let Some(last) = dates.last() else {
        return dates.answer([]);
    };
    let start = if unit == Unit::Year {
        year_start(last, end)
    } else {
        period_start(unit, last)
    };
    dates.between(start, last)
}

/// Вычисляет выражение за период. Дополнительный отбор необязателен.
fn over(eval: &mut Eval<'_>, body: &Node, period: crate::eval::Val, filter: Option<&Node>) -> Out {
    eval.calculate_over(body, &period, filter)
}

fn calendar(eval: &mut Eval<'_>, first: i32, last: i32) -> Out {
    if first > last {
        return Err(Fault::new(
            "начало календаря позже конца",
            "the start date of the calendar is later than the end date",
        ));
    }
    eval.spend((last - first) as usize)?;
    let lines = (first..=last)
        .map(|day| Rc::from([Scalar::Date(f64::from(day))]))
        .collect();
    Ok(Rel::new(vec![crate::eval::header("Date")], lines).into())
}

/// Первое или последнее значение столбца, для которого выражение не пусто, и
/// значение самого выражения.
fn non_blank(
    eval: &mut Eval<'_>,
    a: &[Option<Node>],
    from_end: bool,
) -> Result<(Rel, Scalar), Fault> {
    let rel = match a.need(0)? {
        Node::Column {
            place: Some(place), ..
        } => {
            let context = eval.context.clone();
            Rc::new(crate::eval::combinations_in(
                eval,
                &context,
                &[*place],
                false,
            ))
        }
        node => eval.table(node)?,
    };
    let mut order: Vec<usize> = (0..rel.len()).collect();
    order.sort_by(|x, y| rel.cell(eval.data, *x, 0).rank(&rel.cell(eval.data, *y, 0)));
    if from_end {
        order.reverse();
    }
    let node = a.need(1)?;
    for at in order {
        let single = rel.pick(&[at]);
        let mut found = Scalar::Blank;
        eval.each(&single, |eval, _| {
            // Выражение видит значение и как строку, и как отбор.
            let context = eval.transition();
            found = eval.within(context, |eval| eval.value(node))?;
            Ok(())
        })?;
        if !found.is_blank() {
            return Ok((single, found));
        }
    }
    Ok((rel.pick(&[]), Scalar::Blank))
}
