//! Кредиты, потоки платежей и амортизация.

use super::Row;
use super::date::serial;
use crate::coerce;
use crate::eval::Call;
use crate::numeric::{self, solve, sum};
use crate::value::{ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("PMT", "ssss?s?", |c| {
        let loan = loan(c, 2)?;
        Ok(Value::number(payment(c.number(0)?, c.number(1)?, loan)?))
    }),
    ("PV", "ssss?s?", |c| {
        let (rate, periods, pmt) = (c.number(0)?, c.number(1)?, c.number(2)?);
        let (future, due) = (c.number_or(3, 0.0)?, due(c, 4)?);
        let growth = (1.0 + rate).powf(periods);
        Ok(Value::number(
            -(future + pmt * annuity(rate, periods, due)) / growth,
        ))
    }),
    ("FV", "ssss?s?", |c| {
        let (rate, periods, pmt) = (c.number(0)?, c.number(1)?, c.number(2)?);
        let (present, due) = (c.number_or(3, 0.0)?, due(c, 4)?);
        Ok(Value::number(future(rate, periods, pmt, present, due)))
    }),
    ("NPER", "ssss?s?", periods),
    ("RATE", "ssss?s?s?", rate),
    ("IPMT", "sssss?s?", |c| part(c, true)),
    ("PPMT", "sssss?s?", |c| part(c, false)),
    ("CUMIPMT", "ssssss", |c| cumulative(c, true)),
    ("CUMPRINC", "ssssss", |c| cumulative(c, false)),
    ("ISPMT", "ssss", |c| {
        let (rate, period) = (c.number(0)?, c.number(1)?);
        let (periods, present) = (c.number(2)?, c.number(3)?);
        if periods == 0.0 {
            return Err(ErrorKind::Div0);
        }
        Ok(Value::number(present * rate * (period / periods - 1.0)))
    }),
    ("NPV", "sr+", |c| {
        let rate = c.number(0)?;
        if rate == -1.0 {
            return Err(ErrorKind::Div0);
        }
        let mut flows = Vec::new();
        for index in 1..c.len() {
            flows.extend(c.flows_in(index)?);
        }
        Ok(Value::number(discounted(rate, &flows) / (1.0 + rate)))
    }),
    ("IRR", "as?", internal_rate),
    ("MIRR", "ass", modified_rate),
    ("XNPV", "srr", |c| {
        if matches!(c.raw(0), Value::Bool(_)) {
            return Err(ErrorKind::Value);
        }
        let rate = c.number(0)?;
        let flows = dated_flows(c, 1, 2)?;
        if rate <= 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(dated_value(rate, &flows)))
    }),
    ("XIRR", "rrs?", dated_rate),
    ("EFFECT", "ss", |c| {
        let (rate, periods) = (c.number(0)?, c.number(1)?.trunc());
        if rate <= 0.0 || periods < 1.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number((1.0 + rate / periods).powf(periods) - 1.0))
    }),
    ("NOMINAL", "ss", |c| {
        let (rate, periods) = (c.number(0)?, c.number(1)?.trunc());
        if rate <= 0.0 || periods < 1.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(
            ((1.0 + rate).powf(1.0 / periods) - 1.0) * periods,
        ))
    }),
    ("FVSCHEDULE", "sr", |c| {
        let principal = c.number(0)?;
        let language = c.language();
        let mut total = principal;
        c.visit(1, |value, _| {
            total *= 1.0 + coerce::to_number(value, language)?;
            Ok(())
        })?;
        Ok(Value::number(total))
    }),
    ("PDURATION", "sss", |c| {
        let (rate, present, future) = (c.number(0)?, c.number(1)?, c.number(2)?);
        if rate <= 0.0 || present <= 0.0 || future <= 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number((future.ln() - present.ln()) / rate.ln_1p()))
    }),
    ("RRI", "sss", |c| {
        let (periods, present, future) = (c.number(0)?, c.number(1)?, c.number(2)?);
        if periods <= 0.0 || present == 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number((future / present).powf(1.0 / periods) - 1.0))
    }),
    ("DOLLARDE", "ss", |c| dollar(c, true)),
    ("DOLLARFR", "ss", |c| dollar(c, false)),
    ("SLN", "sss", |c| {
        let (cost, salvage, life) = (c.number(0)?, c.number(1)?, c.number(2)?);
        if life == 0.0 {
            return Err(ErrorKind::Div0);
        }
        Ok(Value::number((cost - salvage) / life))
    }),
    ("SYD", "ssss", |c| {
        let (cost, salvage) = (c.number(0)?, c.number(1)?);
        let (life, period) = (c.number(2)?, c.number(3)?);
        if life <= 0.0 || period <= 0.0 || period > life || salvage < 0.0 {
            return Err(ErrorKind::Num);
        }
        Ok(Value::number(
            (cost - salvage) * (life - period + 1.0) * 2.0 / (life * (life + 1.0)),
        ))
    }),
    ("DB", "sssss?", fixed_declining),
    ("DDB", "sssss?", |c| {
        let (cost, salvage) = (c.number(0)?, c.number(1)?);
        let (life, period) = (c.number(2)?, c.number(3)?);
        let factor = c.number_or(4, 2.0)?;
        if cost < 0.0
            || salvage < 0.0
            || life <= 0.0
            || period <= 0.0
            || period > life
            || factor <= 0.0
        {
            return Err(ErrorKind::Num);
        }
        let keep = (1.0 - factor / life).max(0.0);
        let before = cost * keep.powf(period - 1.0);
        let after = cost * keep.powf(period);
        Ok(Value::number((before - after.max(salvage)).max(0.0)))
    }),
    ("VDB", "ssssss?s?", variable_declining),
    ("AMORLINC", "sssssss?", |c| amortization(c, false)),
    ("AMORDEGRC", "sssssss?", |c| amortization(c, true)),
];

/// Текущая стоимость, будущая стоимость и срок платежа.
#[derive(Debug, Clone, Copy)]
struct Loan {
    present: f64,
    future: f64,
    due: f64,
}

/// Платёж в начале периода — 1, в конце — 0.
fn due(call: &mut Call<'_, '_>, index: usize) -> Result<f64, ErrorKind> {
    Ok(if call.number_or(index, 0.0)? == 0.0 {
        0.0
    } else {
        1.0
    })
}

fn loan(call: &mut Call<'_, '_>, from: usize) -> Result<Loan, ErrorKind> {
    Ok(Loan {
        present: call.number(from)?,
        future: call.number_or(from + 1, 0.0)?,
        due: due(call, from + 2)?,
    })
}

/// Будущая стоимость платежей по единице за период.
fn annuity(rate: f64, periods: f64, due: f64) -> f64 {
    if rate == 0.0 {
        return periods;
    }
    (1.0 + rate * due) * (periods * rate.ln_1p()).exp_m1() / rate
}

fn future(rate: f64, periods: f64, pmt: f64, present: f64, due: f64) -> f64 {
    -(present * (1.0 + rate).powf(periods) + pmt * annuity(rate, periods, due))
}

fn payment(rate: f64, periods: f64, loan: Loan) -> Result<f64, ErrorKind> {
    if periods == 0.0 || rate <= -1.0 {
        return Err(ErrorKind::Num);
    }
    let growth = (1.0 + rate).powf(periods);
    Ok(-(loan.present * growth + loan.future) / annuity(rate, periods, loan.due))
}

fn periods(call: &mut Call<'_, '_>) -> Output {
    let (rate, pmt) = (call.number(0)?, call.number(1)?);
    let loan = loan(call, 2)?;
    if rate == 0.0 {
        if pmt == 0.0 {
            return Err(ErrorKind::Num);
        }
        return Ok(Value::number(-(loan.present + loan.future) / pmt));
    }
    let level = pmt * (1.0 + rate * loan.due);
    let ratio = (level - loan.future * rate) / (level + loan.present * rate);
    if rate <= -1.0 || ratio.is_nan() || ratio <= 0.0 {
        return Err(ErrorKind::Num);
    }
    Ok(Value::number(ratio.ln() / rate.ln_1p()))
}

/// Сетка ставок для поиска корня, когда приближение не сходится.
fn rate_grid() -> Vec<f64> {
    let mut grid = vec![
        -0.999_999, -0.99, -0.95, -0.9, -0.8, -0.7, -0.6, -0.5, -0.4, -0.3, -0.2,
    ];
    grid.extend((-100..0).map(|step| f64::from(step) / 1000.0));
    grid.push(1e-9);
    grid.extend((1..200).map(|step| f64::from(step) / 1000.0));
    grid.extend((20..1000).map(|step| f64::from(step) / 100.0));
    grid.extend([20.0, 50.0, 100.0, 1000.0, 1e4, 1e6]);
    grid
}

fn find_rate(function: impl Fn(f64) -> f64, guess: f64) -> Output {
    solve::newton(&function, guess, |rate| rate > -1.0)
        .filter(|rate| *rate > -1.0)
        .or_else(|| solve::scan(&function, &rate_grid(), guess))
        .map(Value::number)
        .ok_or(ErrorKind::Num)
}

fn rate(call: &mut Call<'_, '_>) -> Output {
    let (periods, pmt) = (call.number(0)?, call.number(1)?);
    let loan = loan(call, 2)?;
    let guess = call.number_or(5, 0.1)?;
    if periods <= 0.0 || guess <= -1.0 {
        return Err(ErrorKind::Num);
    }
    let value = |rate: f64| {
        // Сдвиг от нуля убирает устранимую особенность.
        let rate = if rate.abs() < 1e-12 { 0.0 } else { rate };
        loan.future - future(rate, periods, pmt, loan.present, loan.due)
    };
    if value(0.0).abs() < 1e-9 * (loan.present.abs() + pmt.abs()) {
        return Ok(Value::Number(0.0));
    }
    find_rate(value, guess)
}

fn interest(rate: f64, period: f64, pmt: f64, loan: Loan) -> f64 {
    if loan.due == 1.0 {
        if period == 1.0 {
            return 0.0;
        }
        return (future(rate, period - 2.0, pmt, loan.present, 1.0) - pmt) * rate;
    }
    future(rate, period - 1.0, pmt, loan.present, 0.0) * rate
}

fn part(call: &mut Call<'_, '_>, of_interest: bool) -> Output {
    let (rate, period, periods) = (call.number(0)?, call.number(1)?, call.number(2)?);
    let loan = loan(call, 3)?;
    if period < 1.0 || period >= periods + 1.0 {
        return Err(ErrorKind::Num);
    }
    let pmt = payment(rate, periods, loan)?;
    let interest = interest(rate, period, pmt, loan);
    Ok(Value::number(if of_interest {
        interest
    } else {
        pmt - interest
    }))
}

fn cumulative(call: &mut Call<'_, '_>, of_interest: bool) -> Output {
    let (rate, periods, present) = (call.number(0)?, call.number(1)?, call.number(2)?);
    let (start, end) = (call.number(3)?.ceil(), call.number(4)?.floor());
    let kind = call.number(5)?;
    if rate <= 0.0
        || periods <= 0.0
        || present <= 0.0
        || start < 1.0
        || end < start
        || end > periods
        || (kind != 0.0 && kind != 1.0)
    {
        return Err(ErrorKind::Num);
    }
    let loan = Loan {
        present,
        future: 0.0,
        due: kind,
    };
    let pmt = payment(rate, periods, loan)?;
    Ok(Value::number(sum((start as u64..=end as u64).map(
        |period| {
            let interest = interest(rate, period as f64, pmt, loan);
            if of_interest {
                interest
            } else {
                pmt - interest
            }
        },
    ))))
}

/// Стоимость потока на дату первого платежа.
fn discounted(rate: f64, flows: &[f64]) -> f64 {
    let step = 1.0 / (1.0 + rate);
    let mut factor = 1.0;
    sum(flows.iter().map(|flow| {
        let value = flow * factor;
        factor *= step;
        value
    }))
}

fn both_signs(flows: impl Iterator<Item = f64> + Clone) -> Result<(), ErrorKind> {
    if flows.clone().any(|x| x > 0.0) && flows.clone().any(|x| x < 0.0) {
        Ok(())
    } else {
        Err(ErrorKind::Num)
    }
}

fn internal_rate(call: &mut Call<'_, '_>) -> Output {
    let flows = call.flows_in(0)?;
    let guess = call.number_or(1, 0.1)?;
    both_signs(flows.iter().copied())?;
    find_rate(|rate| discounted(rate, &flows), guess)
}

fn modified_rate(call: &mut Call<'_, '_>) -> Output {
    let flows = call.flows_in(0)?;
    let (finance, reinvest) = (call.number(1)?, call.number(2)?);
    let negative: Vec<f64> = flows.iter().map(|x| x.min(0.0)).collect();
    let positive: Vec<f64> = flows.iter().map(|x| x.max(0.0)).collect();
    // Без поступлений Excel отвечает −100 %, без вложений делить не на что.
    if negative.iter().all(|own| *own == 0.0) {
        return Err(ErrorKind::Div0);
    }
    let last = flows.len() as f64 - 1.0;
    let gained = discounted(reinvest, &positive) * (1.0 + reinvest).powf(last);
    let spent = -discounted(finance, &negative);
    Ok(Value::number((gained / spent).powf(1.0 / last) - 1.0))
}

fn dated_flows(
    call: &mut Call<'_, '_>,
    values: usize,
    dates: usize,
) -> Result<Vec<(f64, f64)>, ErrorKind> {
    let language = call.language();
    // У одиночного аргумента Excel проверяет тип до сравнения длин рядов.
    for index in [values, dates] {
        match call.raw(index) {
            Value::Bool(_) => return Err(ErrorKind::Value),
            Value::Text(_) => {
                call.number(index)?;
            }
            _ => {}
        }
    }
    let amounts = call.array(values)?;
    let days = call.array(dates)?;
    if amounts.len() != days.len() {
        return Err(ErrorKind::Num);
    }
    let mut output = Vec::with_capacity(amounts.len());
    for (amount, day) in amounts.cells().iter().zip(days.cells()) {
        output.push((
            coerce::to_number(amount, language)?,
            coerce::to_number(day, language)?.trunc(),
        ));
    }
    let first = output.first().ok_or(ErrorKind::Na)?.1;
    if output.iter().any(|(_, day)| *day < first) {
        return Err(ErrorKind::Num);
    }
    Ok(output)
}

fn dated_value(rate: f64, flows: &[(f64, f64)]) -> f64 {
    let first = flows[0].1;
    sum(flows
        .iter()
        .map(|(amount, day)| amount / (1.0 + rate).powf((day - first) / 365.0)))
}

fn dated_rate(call: &mut Call<'_, '_>) -> Output {
    let flows = dated_flows(call, 0, 1)?;
    if matches!(call.raw(2), Value::Bool(_)) {
        return Err(ErrorKind::Value);
    }
    let guess = call.number_or(2, 0.1)?;
    if guess <= -1.0 {
        return Err(ErrorKind::Num);
    }
    both_signs(flows.iter().map(|flow| flow.0))?;
    let value = |rate: f64| dated_value(rate, &flows);
    Ok(match find_rate(value, guess)? {
        Value::Number(root) => Value::number(halved(value, guess, root)),
        other => other,
    })
}

/// Excel ищет ставку ЧИСТВНДОХ делением отрезка пополам и останавливается на
/// шаге меньше 1e-8. Ответ лежит на сетке `guess / 2ⁿ`, на той стороне корня,
/// где чистая стоимость не больше нуля. Эталон 0,3733625352382659 равен
/// `0,1 · 62639839 / 2²⁴`.
fn halved(value: impl Fn(f64) -> f64, guess: f64, root: f64) -> f64 {
    const ACCURACY: f64 = 1e-8;
    let mut step = guess.abs();
    if step < ACCURACY {
        return root;
    }
    while step >= ACCURACY {
        step /= 2.0;
    }
    let below = (root / step).floor();
    [below, below + 1.0]
        .into_iter()
        .map(|index| index * step)
        .find(|rate| *rate > -1.0 && value(*rate) <= 0.0)
        .unwrap_or(root)
}

fn dollar(call: &mut Call<'_, '_>, to_decimal: bool) -> Output {
    let (value, fraction) = (call.number(0)?, call.number(1)?.trunc());
    if fraction < 0.0 {
        return Err(ErrorKind::Num);
    }
    if fraction == 0.0 {
        return Err(ErrorKind::Div0);
    }
    let scale = 10f64.powf(fraction.log10().ceil());
    let part = value.fract();
    let moved = if to_decimal {
        part * scale / fraction
    } else {
        part * fraction / scale
    };
    Ok(Value::number(value.trunc() + moved))
}

fn fixed_declining(call: &mut Call<'_, '_>) -> Output {
    let (cost, salvage) = (call.number(0)?, call.number(1)?);
    let (life, period) = (call.number(2)?.trunc(), call.number(3)?.trunc());
    let months = call.number_or(4, 12.0)?.trunc();
    if cost < 0.0
        || salvage < 0.0
        || life <= 0.0
        || period < 1.0
        || !(1.0..=12.0).contains(&months)
        || period > life + f64::from(u8::from(months < 12.0))
    {
        return Err(ErrorKind::Num);
    }
    if cost == 0.0 {
        return Ok(Value::Number(0.0));
    }
    let rate = numeric::round(1.0 - (salvage / cost).powf(1.0 / life), 3);
    let mut written_off = cost * rate * months / 12.0;
    if period == 1.0 {
        return Ok(Value::number(written_off));
    }
    for _ in 2..period as u64 {
        written_off += (cost - written_off) * rate;
    }
    let share = if period > life {
        (12.0 - months) / 12.0
    } else {
        1.0
    };
    Ok(Value::number((cost - written_off) * rate * share))
}

/// Накопленная амортизация к моменту `time` с переходом на линейный метод.
fn written_off(cost: f64, salvage: f64, life: f64, time: f64, factor: f64, switch: bool) -> f64 {
    let mut book = cost;
    let mut total = 0.0;
    let mut period = 0.0;
    while period < time {
        let left = (book - salvage).max(0.0);
        let declining = (book * factor / life).min(left);
        let amount = if switch && life > period {
            declining.max(left / (life - period)).min(left)
        } else {
            declining
        };
        total += amount * (time - period).min(1.0);
        book -= amount;
        period += 1.0;
    }
    total
}

fn variable_declining(call: &mut Call<'_, '_>) -> Output {
    let (cost, salvage, life) = (call.number(0)?, call.number(1)?, call.number(2)?);
    let (start, end) = (call.number(3)?, call.number(4)?);
    let factor = call.number_or(5, 2.0)?;
    let switch = !call.bool_or(6, false)?;
    if cost < 0.0
        || salvage < 0.0
        || life <= 0.0
        || life > 1e6
        || start < 0.0
        || end < start
        || end > life
        || factor <= 0.0
    {
        return Err(ErrorKind::Num);
    }
    let until = |time| written_off(cost, salvage, life, time, factor, switch);
    Ok(Value::number(until(end) - until(start)))
}

fn amortization(call: &mut Call<'_, '_>, declining: bool) -> Output {
    let cost = call.number(0)?;
    let (bought, first) = (serial(call, 1)?.floor(), serial(call, 2)?.floor());
    let (salvage, period, rate) = (call.number(3)?, call.number(4)?.trunc(), call.number(5)?);
    let basis = call.integer_or(6, 0)?;
    if cost <= 0.0
        || salvage < 0.0
        || salvage > cost
        || period < 0.0
        || rate <= 0.0
        || bought > first
        || basis == 2
    {
        return Err(ErrorKind::Num);
    }
    let start = super::date::year_fraction(bought, first, basis)?;
    if !declining {
        let full = cost * rate;
        let opening = full * start;
        let count = ((cost - salvage - opening) / full).trunc();
        return Ok(Value::number(if period == 0.0 {
            opening
        } else if period <= count {
            full
        } else if period == count + 1.0 {
            cost - salvage - full * count - opening
        } else {
            0.0
        }));
    }
    let life = 1.0 / rate;
    let coefficient = match life {
        life if life < 3.0 => 1.0,
        life if life < 5.0 => 1.5,
        life if life <= 6.0 => 2.0,
        _ => 2.5,
    };
    let rate = rate * coefficient;
    let mut book = cost;
    let mut amount = (start * rate * cost).round();
    book -= amount;
    let mut left = book - salvage;
    for step in 0..period as u64 {
        amount = (rate * book).round();
        left -= amount;
        if left < 0.0 {
            return Ok(Value::number(if period as u64 - step <= 1 {
                (book * 0.5).round()
            } else {
                0.0
            }));
        }
        book -= amount;
    }
    Ok(Value::number(amount))
}
