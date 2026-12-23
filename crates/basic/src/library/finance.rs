//! Финансовые функции. Знаки как в Office: полученное положительно,
//! выплаченное отрицательно.

use super::{Arguments, Function, plain};
use crate::fault::Fault;
use crate::value::{Rules, Value};

type Output = Result<Value, Fault>;

/// Сколько приближений делать в поиске ставки.
const MAX_STEPS: usize = 100;
const PRECISION: f64 = 1e-9;

pub(super) static TABLE: &[Function] = &[
    plain(
        "ddb",
        &["cost", "salvage", "life", "period", "factor"],
        4,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let (cost, rest, life) = (own.number(0)?, own.number(1)?, own.number(2)?);
            let (period, factor) = (own.number(3)?, own.number_or(4, 2.0)?);
            let is_right =
                cost >= 0.0 && rest >= 0.0 && period >= 1.0 && period <= life && factor > 0.0;
            if !is_right {
                return Err(Fault::ARGUMENT);
            }
            let rate = (factor / life).min(1.0);
            let before = cost * (1.0 - rate).powf(period - 1.0);
            done((before * rate).min(before - rest).max(0.0))
        },
    ),
    plain(
        "fv",
        &["rate", "nper", "pmt", "pv", "due"],
        3,
        |rules, own| {
            let own = Arguments::new(rules, own);
            done(future(
                own.number(0)?,
                own.number(1)?,
                own.number(2)?,
                own.number_or(3, 0.0)?,
                due(&own, 4)?,
            ))
        },
    ),
    plain(
        "ipmt",
        &["rate", "per", "nper", "pv", "fv", "due"],
        4,
        |rules, own| done(interest(&Arguments::new(rules, own))?),
    ),
    plain("irr", &["values", "guess"], 1, |rules, own| {
        let arguments = Arguments::new(rules, own);
        let flows = flows(rules, &own[0])?;
        solve(arguments.number_or(1, 0.1)?, |rate| present(rate, &flows))
    }),
    plain(
        "mirr",
        &["values", "finance_rate", "reinvest_rate"],
        3,
        |rules, own| {
            let arguments = Arguments::new(rules, own);
            let flows = flows(rules, &own[0])?;
            let (borrow, invest) = (arguments.number(1)?, arguments.number(2)?);
            let side = |keep: fn(f64) -> bool| -> Vec<f64> {
                flows
                    .iter()
                    .map(|own| if keep(*own) { *own } else { 0.0 })
                    .collect()
            };
            let (gain, loss) = (side(|own| own > 0.0), side(|own| own < 0.0));
            let last = flows.len() as f64 - 1.0;
            let top = present(invest, &gain) * (1.0 + invest).powf(last);
            done((-top / present(borrow, &loss)).powf(1.0 / last) - 1.0)
        },
    ),
    plain(
        "nper",
        &["rate", "pmt", "pv", "fv", "due"],
        3,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let (rate, pay, now) = (own.number(0)?, own.number(1)?, own.number(2)?);
            let (then, due) = (own.number_or(3, 0.0)?, due(&own, 4)?);
            if rate == 0.0 {
                return done(-(now + then) / pay);
            }
            let own = pay * (1.0 + rate * due) / rate;
            done(((own - then) / (own + now)).ln() / (1.0 + rate).ln())
        },
    ),
    plain("npv", &["rate", "values"], 2, |rules, own| {
        let rate = Arguments::new(rules, own).number(0)?;
        // Первый платёж приходится на конец первого периода.
        done(present(rate, &flows(rules, &own[1])?) / (1.0 + rate))
    }),
    plain(
        "pmt",
        &["rate", "nper", "pv", "fv", "due"],
        3,
        |rules, own| {
            let own = Arguments::new(rules, own);
            done(payment(
                own.number(0)?,
                own.number(1)?,
                own.number(2)?,
                own.number_or(3, 0.0)?,
                due(&own, 4)?,
            ))
        },
    ),
    plain(
        "ppmt",
        &["rate", "per", "nper", "pv", "fv", "due"],
        4,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let all = payment(
                own.number(0)?,
                own.number(2)?,
                own.number(3)?,
                own.number_or(4, 0.0)?,
                due(&own, 5)?,
            );
            done(all - interest(&own)?)
        },
    ),
    plain(
        "pv",
        &["rate", "nper", "pmt", "fv", "due"],
        3,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let (rate, count, pay) = (own.number(0)?, own.number(1)?, own.number(2)?);
            let (then, due) = (own.number_or(3, 0.0)?, due(&own, 4)?);
            let growth = (1.0 + rate).powf(count);
            done(match rate == 0.0 {
                true => -then - pay * count,
                false => -(then + pay * (1.0 + rate * due) * (growth - 1.0) / rate) / growth,
            })
        },
    ),
    plain(
        "rate",
        &["nper", "pmt", "pv", "fv", "due", "guess"],
        3,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let (count, pay, now) = (own.number(0)?, own.number(1)?, own.number(2)?);
            let (then, due) = (own.number_or(3, 0.0)?, due(&own, 4)?);
            solve(own.number_or(5, 0.1)?, |rate| {
                then - future(rate, count, pay, now, due)
            })
        },
    ),
    plain("sln", &["cost", "salvage", "life"], 3, |rules, own| {
        let own = Arguments::new(rules, own);
        done((own.number(0)? - own.number(1)?) / own.number(2)?)
    }),
    plain(
        "syd",
        &["cost", "salvage", "life", "period"],
        4,
        |rules, own| {
            let own = Arguments::new(rules, own);
            let (life, period) = (own.number(2)?, own.number(3)?);
            if period < 1.0 || period > life {
                return Err(Fault::ARGUMENT);
            }
            let all = life * (life + 1.0) / 2.0;
            done((own.number(0)? - own.number(1)?) * (life - period + 1.0) / all)
        },
    ),
];

fn done(value: f64) -> Output {
    value
        .is_finite()
        .then_some(Value::Double(value))
        .ok_or(Fault::ARGUMENT)
}

/// Платёж в начале периода — 1, в конце — 0.
fn due(own: &Arguments<'_>, at: usize) -> Result<f64, Fault> {
    Ok(if own.number_or(at, 0.0)? == 0.0 {
        0.0
    } else {
        1.0
    })
}

fn future(rate: f64, count: f64, pay: f64, now: f64, due: f64) -> f64 {
    if rate == 0.0 {
        return -now - pay * count;
    }
    let growth = (1.0 + rate).powf(count);
    -now * growth - pay * (1.0 + rate * due) * (growth - 1.0) / rate
}

fn payment(rate: f64, count: f64, now: f64, then: f64, due: f64) -> f64 {
    if rate == 0.0 {
        return -(now + then) / count;
    }
    let growth = (1.0 + rate).powf(count);
    -(now * growth + then) * rate / ((1.0 + rate * due) * (growth - 1.0))
}

/// Проценты в платеже за период.
fn interest(own: &Arguments<'_>) -> Result<f64, Fault> {
    let (rate, period, count, now) = (
        own.number(0)?,
        own.number(1)?,
        own.number(2)?,
        own.number(3)?,
    );
    let (then, due) = (own.number_or(4, 0.0)?, due(own, 5)?);
    if period < 1.0 || period > count {
        return Err(Fault::ARGUMENT);
    }
    let pay = payment(rate, count, now, then, due);
    if due == 1.0 && period == 1.0 {
        return Ok(0.0);
    }
    let left = future(rate, period - 1.0, pay, now, due);
    Ok(match due == 1.0 {
        true => (left - pay) * rate / (1.0 + rate),
        false => left * rate,
    })
}

fn flows(rules: Rules, own: &Value) -> Result<Vec<f64>, Fault> {
    let Value::Array(own) = own else {
        return Err(Fault::TYPE);
    };
    let own: Result<Vec<f64>, _> = own
        .items()
        .iter()
        .map(|own| own.number_in(rules.locale))
        .collect();
    own.and_then(|own| {
        if own.is_empty() {
            Err(Fault::ARGUMENT)
        } else {
            Ok(own)
        }
    })
}

/// Стоимость потока, первый платёж — сейчас.
fn present(rate: f64, flows: &[f64]) -> f64 {
    flows
        .iter()
        .rev()
        .fold(0.0, |total, own| total / (1.0 + rate) + own)
}

/// Корень методом секущих.
fn solve(guess: f64, value: impl Fn(f64) -> f64) -> Output {
    let (mut one, mut two) = (guess, guess + 0.01);
    let (mut first, mut second) = (value(one), value(two));
    for _ in 0..MAX_STEPS {
        if second.abs() < PRECISION || (two - one).abs() < 1e-14 {
            return done(two);
        }
        let slope = (second - first) / (two - one);
        if slope == 0.0 || !slope.is_finite() {
            break;
        }
        (one, first) = (two, second);
        two -= second / slope;
        // Ставка не бывает ниже минус ста процентов.
        two = two.max(-0.999_999);
        second = value(two);
    }
    Err(Fault::ARGUMENT)
}
