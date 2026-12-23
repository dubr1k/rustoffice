//! Ценные бумаги: купоны, цена, доходность и дюрация.

mod schedule;

use super::Row;
use super::date::{days_360, serial, year_fraction};
use crate::datetime::{self, Date};
use crate::eval::Call;
use crate::numeric::{solve, sum};
use crate::value::{ErrorKind, Value};
use schedule::Schedule;

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("COUPDAYBS", "ssss?", |c| {
        let bond = schedule(c, 2)?;
        Ok(Value::number(bond.elapsed()))
    }),
    ("COUPDAYS", "ssss?", |c| {
        Ok(Value::number(schedule(c, 2)?.coupon_days()))
    }),
    ("COUPDAYSNC", "ssss?", |c| {
        Ok(Value::number(schedule(c, 2)?.days_to_next()))
    }),
    ("COUPNCD", "ssss?", |c| {
        Ok(Value::number(schedule(c, 2)?.next()))
    }),
    ("COUPPCD", "ssss?", |c| {
        Ok(Value::number(schedule(c, 2)?.previous()))
    }),
    ("COUPNUM", "ssss?", |c| {
        Ok(Value::number(schedule(c, 2)?.coupons as f64))
    }),
    ("PRICE", "sssssss?", bond_price),
    ("YIELD", "sssssss?", bond_yield),
    ("DURATION", "ssssss?", |c| duration(c, false)),
    ("MDURATION", "ssssss?", |c| duration(c, true)),
    ("PRICEDISC", "sssss?", |c| {
        let (_, _, years) = term(c, 4)?;
        let (discount, redemption) = (positive(c, 2)?, positive(c, 3)?);
        Ok(Value::number(redemption * (1.0 - discount * years)))
    }),
    ("DISC", "sssss?", |c| {
        let (_, _, years) = term(c, 4)?;
        let (price, redemption) = (positive(c, 2)?, positive(c, 3)?);
        Ok(Value::number((redemption - price) / redemption / years))
    }),
    ("YIELDDISC", "sssss?", |c| {
        let (_, _, years) = term(c, 4)?;
        let (price, redemption) = (positive(c, 2)?, positive(c, 3)?);
        Ok(Value::number((redemption / price - 1.0) / years))
    }),
    ("INTRATE", "sssss?", |c| {
        let (_, _, years) = term(c, 4)?;
        let (invested, redemption) = (positive(c, 2)?, positive(c, 3)?);
        Ok(Value::number((redemption / invested - 1.0) / years))
    }),
    ("RECEIVED", "sssss?", |c| {
        let (_, _, years) = term(c, 4)?;
        let (invested, discount) = (positive(c, 2)?, positive(c, 3)?);
        let share = 1.0 - discount * years;
        if share <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            Ok(Value::number(invested / share))
        }
    }),
    ("PRICEMAT", "ssssss?", |c| at_maturity(c, true)),
    ("YIELDMAT", "ssssss?", |c| at_maturity(c, false)),
    ("ACCRINTM", "sssss?", |c| {
        let (_, _, years) = term(c, 4)?;
        let rate = positive(c, 2)?;
        let par = c.number_or(3, 1000.0)?;
        if par <= 0.0 {
            Err(ErrorKind::Num)
        } else {
            Ok(Value::number(par * rate * years))
        }
    }),
    ("ACCRINT", "sssssss?s?", accrued_interest),
    ("TBILLPRICE", "sss", |c| {
        let days = bill(c)?;
        let price = 100.0 * (1.0 - positive(c, 2)? * days / 360.0);
        if price < 0.0 {
            Err(ErrorKind::Num)
        } else {
            Ok(Value::number(price))
        }
    }),
    ("TBILLYIELD", "sss", |c| {
        let days = bill(c)?;
        let price = positive(c, 2)?;
        Ok(Value::number((100.0 - price) / price * 360.0 / days))
    }),
    ("TBILLEQ", "sss", bill_equivalent),
    ("ODDFPRICE", "sssssssss?", |c| {
        let (bond, yield_rate) = odd_first(c)?;
        Ok(Value::number(bond.price(yield_rate)))
    }),
    ("ODDFYIELD", "sssssssss?", |c| {
        let (bond, paid) = odd_first(c)?;
        find_yield(|y| bond.price(y) - paid, bond.frequency as f64)
    }),
    ("ODDLPRICE", "ssssssss?", odd_last_price),
    ("ODDLYIELD", "ssssssss?", odd_last_yield),
];

fn positive(call: &mut Call<'_, '_>, index: usize) -> Result<f64, ErrorKind> {
    let value = call.number(index)?;
    if value > 0.0 {
        Ok(value)
    } else {
        Err(ErrorKind::Num)
    }
}

fn not_negative(call: &mut Call<'_, '_>, index: usize) -> Result<f64, ErrorKind> {
    let value = call.number(index)?;
    if value >= 0.0 {
        Ok(value)
    } else {
        Err(ErrorKind::Num)
    }
}

fn basis(call: &mut Call<'_, '_>, index: usize) -> Result<i64, ErrorKind> {
    let basis = call.integer_or(index, 0)?;
    if (0..=4).contains(&basis) {
        Ok(basis)
    } else {
        Err(ErrorKind::Num)
    }
}

fn frequency(call: &mut Call<'_, '_>, index: usize) -> Result<i64, ErrorKind> {
    let frequency = call.integer(index)?;
    if matches!(frequency, 1 | 2 | 4) {
        Ok(frequency)
    } else {
        Err(ErrorKind::Num)
    }
}

/// Две даты по возрастанию и доля года между ними.
fn term(call: &mut Call<'_, '_>, basis_index: usize) -> Result<(f64, f64, f64), ErrorKind> {
    let (start, end) = (serial(call, 0)?.floor(), serial(call, 1)?.floor());
    let basis = basis(call, basis_index)?;
    if start >= end {
        return Err(ErrorKind::Num);
    }
    Ok((start, end, fraction(start, end, basis)?))
}

/// Доля года для бескупонных бумаг: фактические дни делятся на длину года.
fn fraction(start: f64, end: f64, basis: i64) -> Result<f64, ErrorKind> {
    year_fraction(start, end, basis)
}

fn calendar(serial: f64) -> Date {
    datetime::from_serial(serial).unwrap_or(Date {
        year: 1900,
        month: 1,
        day: 1,
    })
}

/// Дата купона за `steps` периодов до опорной. Конец месяца остаётся концом месяца.
fn coupon(anchor: f64, frequency: i64, steps: i64) -> f64 {
    let date = calendar(anchor);
    let last = date.day == datetime::days_in_month(date.year, date.month);
    let months = -steps * 12 / frequency;
    let moved = datetime::add_months(if last { Date { day: 31, ..date } } else { date }, months);
    moved.map_or(0.0, datetime::to_serial)
}

/// Дни между датами по базису.
fn day_count(from: f64, to: f64, basis: i64) -> f64 {
    match basis {
        0 => days_360(calendar(from), calendar(to), false),
        4 => days_360(calendar(from), calendar(to), true),
        _ => to - from,
    }
}

fn period_length(from: f64, to: f64, frequency: i64, basis: i64) -> f64 {
    match basis {
        1 => to - from,
        3 => 365.0 / frequency as f64,
        _ => 360.0 / frequency as f64,
    }
}

fn schedule(call: &mut Call<'_, '_>, frequency_index: usize) -> Result<Schedule, ErrorKind> {
    let (settlement, maturity) = (serial(call, 0)?.floor(), serial(call, 1)?.floor());
    let frequency = frequency(call, frequency_index)?;
    let basis = basis(call, frequency_index + 1)?;
    Schedule::new(settlement, maturity, frequency, basis)
}

fn price(bond: Schedule, rate: f64, yield_rate: f64, redemption: f64) -> f64 {
    let frequency = bond.frequency as f64;
    let period = bond.period();
    let passed = bond.elapsed() / period;
    // Цена учитывает остаток расчётного периода, в том числе при Actual/365.
    let ahead = 1.0 - passed;
    let payment = 100.0 * rate / frequency;
    if bond.coupons == 1 {
        return (redemption + payment) / (1.0 + ahead * yield_rate / frequency) - passed * payment;
    }
    let step = 1.0 + yield_rate / frequency;
    let last = bond.coupons as f64 - 1.0 + ahead;
    redemption / step.powf(last)
        + sum((0..bond.coupons).map(|k| payment / step.powf(k as f64 + ahead)))
        - payment * passed
}

fn bond_price(call: &mut Call<'_, '_>) -> Output {
    let bond = schedule(call, 5)?;
    let (rate, yield_rate) = (not_negative(call, 2)?, not_negative(call, 3)?);
    let redemption = positive(call, 4)?;
    Ok(Value::number(price(bond, rate, yield_rate, redemption)))
}

fn find_yield(function: impl Fn(f64) -> f64, limit: f64) -> Output {
    solve::newton(&function, 0.1, |rate| rate > -limit)
        .or_else(|| solve::bisect(&function, -limit * 0.999, 1000.0))
        .map(Value::number)
        .ok_or(ErrorKind::Num)
}

fn bond_yield(call: &mut Call<'_, '_>) -> Output {
    let bond = schedule(call, 5)?;
    let rate = not_negative(call, 2)?;
    let (paid, redemption) = (positive(call, 3)?, positive(call, 4)?);
    if bond.coupons == 1 {
        let frequency = bond.frequency as f64;
        let (period, remaining) = bond.last_coupon();
        // 30-е и 31-е могут соответствовать одному дню на базисе 30/360.
        if remaining == 0.0 {
            return Ok(Value::Number(0.0));
        }
        let passed = bond.elapsed() / period;
        let payment = rate / frequency;
        let cost = paid / 100.0 + passed * payment;
        let gain = (redemption / 100.0 + payment - cost) / cost;
        return Ok(Value::number(gain * frequency * period / remaining));
    }
    find_yield(
        |y| price(bond, rate, y, redemption) - paid,
        bond.frequency as f64,
    )
}

fn duration(call: &mut Call<'_, '_>, modified: bool) -> Output {
    let bond = schedule(call, 4)?;
    let (rate, yield_rate) = (not_negative(call, 2)?, not_negative(call, 3)?);
    let frequency = bond.frequency as f64;
    let ahead = 1.0 - bond.elapsed() / bond.period();
    let step = 1.0 + yield_rate / frequency;
    let payment = 100.0 * rate / frequency;
    let (mut weighted, mut total) = (0.0, 0.0);
    for k in 0..bond.coupons {
        let time = k as f64 + ahead;
        let amount = payment + if k == bond.coupons - 1 { 100.0 } else { 0.0 };
        let value = amount / step.powf(time);
        weighted += time * value;
        total += value;
    }
    let years = weighted / total / frequency;
    Ok(Value::number(if modified { years / step } else { years }))
}

fn at_maturity(call: &mut Call<'_, '_>, to_price: bool) -> Output {
    let (settlement, maturity) = (serial(call, 0)?.floor(), serial(call, 1)?.floor());
    let issue = serial(call, 2)?.floor();
    let rate = not_negative(call, 3)?;
    let given = not_negative(call, 4)?;
    let basis = basis(call, 5)?;
    if settlement >= maturity || issue > settlement {
        return Err(ErrorKind::Num);
    }
    let whole = fraction(issue, maturity, basis)?;
    let passed = fraction(issue, settlement, basis)?;
    let ahead = fraction(settlement, maturity, basis)?;
    Ok(Value::number(if to_price {
        (100.0 + whole * rate * 100.0) / (1.0 + ahead * given) - passed * rate * 100.0
    } else {
        if given == 0.0 {
            return Err(ErrorKind::Num);
        }
        ((1.0 + whole * rate) / (given / 100.0 + passed * rate) - 1.0) / ahead
    }))
}

/// Начисленная доля купонов от `from` до `to` по периодам, считая от опорной даты.
fn accrued(anchor: f64, from: f64, to: f64, frequency: i64, basis: i64) -> f64 {
    let mut steps = 0;
    while coupon(anchor, frequency, steps) > from {
        steps += 1;
    }
    while coupon(anchor, frequency, steps) <= from {
        steps -= 1;
    }
    let mut total = 0.0;
    loop {
        let (start, end) = (
            coupon(anchor, frequency, steps + 1),
            coupon(anchor, frequency, steps),
        );
        let low = from.max(start);
        let high = to.min(end);
        if high > low {
            total += day_count(low, high, basis) / period_length(start, end, frequency, basis);
        }
        if end >= to {
            return total;
        }
        steps -= 1;
    }
}

fn accrued_interest(call: &mut Call<'_, '_>) -> Output {
    let (issue, first) = (serial(call, 0)?.floor(), serial(call, 1)?.floor());
    let settlement = serial(call, 2)?.floor();
    let rate = positive(call, 3)?;
    let par = if call.is_missing(4) {
        1000.0
    } else {
        positive(call, 4)?
    };
    let frequency = frequency(call, 5)?;
    let basis = basis(call, 6)?;
    let from_issue = call.bool_or(7, true)?;
    if issue >= settlement {
        return Err(ErrorKind::Num);
    }
    let start = if !from_issue && settlement > first {
        first
    } else {
        issue
    };
    let share = if basis == 1 {
        accrued(first, start, settlement, frequency, basis) / frequency as f64
    } else {
        fraction(start, settlement, basis)?
    };
    Ok(Value::number(par * rate * share))
}

fn bill(call: &mut Call<'_, '_>) -> Result<f64, ErrorKind> {
    let (settlement, maturity) = (serial(call, 0)?.floor(), serial(call, 1)?.floor());
    let days = maturity - settlement;
    // Казначейский вексель живёт не больше года.
    let limit = datetime::add_months(calendar(settlement), 12).map_or(0.0, datetime::to_serial);
    if days <= 0.0 || maturity > limit {
        Err(ErrorKind::Num)
    } else {
        Ok(days)
    }
}

fn bill_equivalent(call: &mut Call<'_, '_>) -> Output {
    let days = bill(call)?;
    let discount = positive(call, 2)?;
    if days <= 182.0 {
        return Ok(Value::number(365.0 * discount / (360.0 - discount * days)));
    }
    let price = 1.0 - discount * days / 360.0;
    let year = if days == 366.0 { 366.0 } else { 365.0 };
    let term = days / year;
    let inner = term * term - (2.0 * term - 1.0) * (1.0 - 1.0 / price);
    if price <= 0.0 || inner < 0.0 {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(
        2.0 * (inner.sqrt() - term) / (2.0 * term - 1.0),
    ))
}

/// Бумага с необычным первым периодом.
#[derive(Debug, Clone, Copy)]
struct OddFirst {
    settlement: f64,
    maturity: f64,
    issue: f64,
    first: f64,
    rate: f64,
    redemption: f64,
    frequency: i64,
    basis: i64,
}

impl OddFirst {
    fn price(self, yield_rate: f64) -> f64 {
        let frequency = self.frequency as f64;
        let step = 1.0 + yield_rate / frequency;
        let payment = 100.0 * self.rate / frequency;
        // Купоны после первого.
        let mut regular = 0;
        while coupon(self.maturity, self.frequency, regular) > self.first {
            regular += 1;
        }
        let accrue = |from, to| accrued(self.first, from, to, self.frequency, self.basis);
        let until_first = accrue(self.settlement, self.first);
        let first_share = accrue(self.issue, self.first);
        let passed = accrue(self.issue, self.settlement);
        self.redemption / step.powf(regular as f64 + until_first)
            + payment * first_share / step.powf(until_first)
            + sum((1..=regular).map(|k| payment / step.powf(k as f64 + until_first)))
            - payment * passed
    }
}

fn odd_first(call: &mut Call<'_, '_>) -> Result<(OddFirst, f64), ErrorKind> {
    let bond = OddFirst {
        settlement: serial(call, 0)?.floor(),
        maturity: serial(call, 1)?.floor(),
        issue: serial(call, 2)?.floor(),
        first: serial(call, 3)?.floor(),
        rate: not_negative(call, 4)?,
        redemption: positive(call, 6)?,
        frequency: frequency(call, 7)?,
        basis: basis(call, 8)?,
    };
    let given = not_negative(call, 5)?;
    if bond.issue >= bond.settlement || bond.settlement >= bond.first || bond.first >= bond.maturity
    {
        return Err(ErrorKind::Num);
    }
    Ok((bond, given))
}

/// Бумага с необычным последним периодом: доли купона до расчёта, после и целиком.
fn odd_last(call: &mut Call<'_, '_>) -> Result<(f64, f64, f64, f64), ErrorKind> {
    let (settlement, maturity) = (serial(call, 0)?.floor(), serial(call, 1)?.floor());
    let last = serial(call, 2)?.floor();
    let frequency = frequency(call, 6)?;
    let basis = basis(call, 7)?;
    if last >= settlement || settlement >= maturity {
        return Err(ErrorKind::Num);
    }
    let accrue = |from, to| accrued(last, from, to, frequency, basis);
    Ok((
        accrue(last, settlement),
        accrue(settlement, maturity),
        accrue(last, maturity),
        frequency as f64,
    ))
}

fn odd_last_price(call: &mut Call<'_, '_>) -> Output {
    let (passed, ahead, whole, frequency) = odd_last(call)?;
    let (rate, yield_rate) = (not_negative(call, 3)?, not_negative(call, 4)?);
    let redemption = positive(call, 5)?;
    let payment = 100.0 * rate / frequency;
    let value = (redemption + whole * payment) / (ahead * yield_rate / frequency + 1.0);
    Ok(Value::number(value - passed * payment))
}

fn odd_last_yield(call: &mut Call<'_, '_>) -> Output {
    let (passed, ahead, whole, frequency) = odd_last(call)?;
    let rate = not_negative(call, 3)?;
    let (paid, redemption) = (positive(call, 4)?, positive(call, 5)?);
    let payment = 100.0 * rate / frequency;
    let cost = paid + passed * payment;
    Ok(Value::number(
        (redemption + whole * payment - cost) / cost * frequency / ahead,
    ))
}
