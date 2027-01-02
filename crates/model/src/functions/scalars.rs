//! Логика, проверки типов и математика.

use ro_calc::numeric;

use super::{ANY, Arguments, Function, blank, logical, number, plain};
use crate::eval::{Eval, Node, Out, Val};
use crate::fault::Fault;
use crate::scalar::Scalar;

macro_rules! math {
    ($name:literal, $of:expr) => {
        plain($name, 1, 1, |eval, a| {
            let of: fn(f64) -> f64 = $of;
            match a.number(0, eval)? {
                Some(value) => checked(of(value)),
                None => blank(),
            }
        })
    };
}

macro_rules! round {
    ($name:literal, $of:expr) => {
        plain($name, 1, 2, |eval, a| {
            let of: fn(f64, i32) -> f64 = $of;
            let digits = a.number_or(1, eval, 0.0)? as i32;
            match a.number(0, eval)? {
                Some(value) => number(of(value, digits)),
                None => blank(),
            }
        })
    };
}

macro_rules! is {
    ($name:literal, $test:pat) => {
        plain($name, 1, 1, |eval, a| {
            logical(matches!(a.value(0, eval)?, $test))
        })
    };
}

pub(super) static TABLE: &[Function] = &[
    math!("ABS", f64::abs),
    math!("ACOS", f64::acos),
    math!("ASIN", f64::asin),
    math!("ATAN", f64::atan),
    plain("AND", 2, 2, |eval, a| {
        logical(a.value(0, eval)?.logical()? && a.value(1, eval)?.logical()?)
    }),
    plain("BLANK", 0, 0, |_, _| blank()),
    plain("CEILING", 2, 2, |eval, a| {
        multiple(eval, a, |own, step| (own / step).ceil() * step)
    }),
    plain("COALESCE", 2, ANY, |eval, a| {
        for at in 0..a.len() {
            let value = a.value(at, eval)?;
            if !value.is_blank() {
                return Ok(value.into());
            }
        }
        blank()
    }),
    plain("COMBIN", 2, 2, |eval, a| {
        let (n, k) = (a.number_or(0, eval, 0.0)?, a.number_or(1, eval, 0.0)?);
        checked(numeric::special::choose(n.trunc(), k.trunc()))
    }),
    plain("CONVERT", 2, 2, |eval, a| {
        let value = a.value(0, eval)?;
        if value.is_blank() {
            return blank();
        }
        Ok(match a.word(1) {
            Some("INTEGER") => Scalar::Number(value.number_or_zero()?.round_ties_even()),
            Some("DOUBLE" | "DECIMAL") => Scalar::Number(value.number_or_zero()?),
            Some("CURRENCY") => Scalar::Number(numeric::round(value.number_or_zero()?, 4)),
            Some("STRING") => Scalar::Text(value.string()),
            Some("BOOLEAN") => Scalar::Logical(value.logical()?),
            Some("DATETIME") => Scalar::Date(value.number_or_zero()?),
            _ => {
                return Err(Fault::new("неизвестный тип данных", "unknown data type"));
            }
        }
        .into())
    }),
    math!("COS", f64::cos),
    plain("CURRENCY", 1, 1, |eval, a| match a.number(0, eval)? {
        Some(value) => number(numeric::round(value, 4)),
        None => blank(),
    }),
    math!("DEGREES", f64::to_degrees),
    plain("DIVIDE", 2, 3, |eval, a| {
        let (top, bottom) = (a.number(0, eval)?, a.number(1, eval)?);
        match (top, bottom) {
            // Без числителя нет и запасного ответа.
            (None, _) => blank(),
            (_, None | Some(0.0)) => Ok(a.value(2, eval)?.into()),
            (Some(top), Some(bottom)) => number(top / bottom),
        }
    }),
    plain("ERROR", 1, 1, |eval, a| {
        let text = a.name(0, eval)?;
        Err(Fault::new(text.clone(), text))
    }),
    math!("EVEN", |own| (own.abs() / 2.0).ceil() * 2.0 * own.signum()),
    math!("EXP", f64::exp),
    plain("FACT", 1, 1, |eval, a| {
        let value = a.number_or(0, eval, 0.0)?;
        let found = super::aggregate::factorial(value.trunc());
        number(found.ok_or_else(bad_number)?)
    }),
    plain("FALSE", 0, 0, |_, _| logical(false)),
    plain("FLOOR", 2, 2, |eval, a| {
        multiple(eval, a, |own, step| (own / step).floor() * step)
    }),
    plain("GCD", 2, 2, |eval, a| {
        let (x, y) = (a.number_or(0, eval, 0.0)?, a.number_or(1, eval, 0.0)?);
        number(gcd(x.abs().trunc(), y.abs().trunc()))
    }),
    plain("IF", 2, 3, branch),
    plain("IF.EAGER", 2, 3, branch),
    plain("IFERROR", 2, 2, |eval, a| match eval.value(a.need(0)?) {
        Ok(Scalar::Number(own)) if !own.is_finite() => Ok(a.value(1, eval)?.into()),
        Ok(value) => Ok(value.into()),
        Err(fault) if fault.is_final => Err(fault),
        Err(_) => Ok(a.value(1, eval)?.into()),
    }),
    math!("INT", f64::floor),
    is!("ISBLANK", Scalar::Blank),
    plain("ISERROR", 1, 1, |eval, a| match eval.value(a.need(0)?) {
        Ok(Scalar::Number(own)) => logical(!own.is_finite()),
        Ok(_) => logical(false),
        Err(fault) if fault.is_final => Err(fault),
        Err(_) => logical(true),
    }),
    plain("ISEVEN", 1, 1, |eval, a| {
        logical(a.number_or(0, eval, 0.0)?.trunc() % 2.0 == 0.0)
    }),
    is!("ISLOGICAL", Scalar::Logical(_)),
    plain("ISNONTEXT", 1, 1, |eval, a| {
        logical(!matches!(a.value(0, eval)?, Scalar::Text(_)))
    }),
    is!("ISNUMBER", Scalar::Number(_) | Scalar::Date(_)),
    plain("ISODD", 1, 1, |eval, a| {
        logical(a.number_or(0, eval, 0.0)?.trunc() % 2.0 != 0.0)
    }),
    is!("ISTEXT", Scalar::Text(_)),
    plain("LCM", 2, 2, |eval, a| {
        let (x, y) = (a.number_or(0, eval, 0.0)?, a.number_or(1, eval, 0.0)?);
        let (x, y) = (x.abs().trunc(), y.abs().trunc());
        number(if x == 0.0 || y == 0.0 {
            0.0
        } else {
            x / gcd(x, y) * y
        })
    }),
    math!("LN", f64::ln),
    plain("LOG", 1, 2, |eval, a| {
        let base = a.number_or(1, eval, 10.0)?;
        match a.number(0, eval)? {
            Some(value) => checked(value.ln() / base.ln()),
            None => blank(),
        }
    }),
    math!("LOG10", f64::log10),
    plain("MOD", 2, 2, |eval, a| {
        let (x, y) = (a.number_or(0, eval, 0.0)?, a.number_or(1, eval, 0.0)?);
        // Знак остатка совпадает со знаком делителя, как в Excel.
        checked(x - y * (x / y).floor())
    }),
    plain("MROUND", 2, 2, |eval, a| {
        multiple(eval, a, |own, step| (own / step).round() * step)
    }),
    plain("NOT", 1, 1, |eval, a| {
        logical(!a.value(0, eval)?.logical()?)
    }),
    math!("ODD", |own| {
        let size = own.abs();
        (((size - 1.0) / 2.0).ceil() * 2.0 + 1.0).max(1.0) * if own < 0.0 { -1.0 } else { 1.0 }
    }),
    plain("OR", 2, 2, |eval, a| {
        logical(a.value(0, eval)?.logical()? || a.value(1, eval)?.logical()?)
    }),
    plain("PI", 0, 0, |_, _| number(std::f64::consts::PI)),
    plain("POWER", 2, 2, |eval, a| {
        checked(a.number_or(0, eval, 0.0)?.powf(a.number_or(1, eval, 0.0)?))
    }),
    plain("QUOTIENT", 2, 2, |eval, a| {
        checked((a.number_or(0, eval, 0.0)? / a.number_or(1, eval, 0.0)?).trunc())
    }),
    math!("RADIANS", f64::to_radians),
    round!("ROUND", numeric::round),
    round!("ROUNDDOWN", numeric::round_down),
    round!("ROUNDUP", numeric::round_up),
    math!("SIGN", |own| if own == 0.0 { 0.0 } else { own.signum() }),
    math!("SIN", f64::sin),
    math!("SQRT", f64::sqrt),
    plain("SWITCH", 3, ANY, |eval, a| {
        let wanted = a.value(0, eval)?;
        let mut at = 1;
        while at + 1 < a.len() {
            let own = a.value(at, eval)?;
            // Пустое значение здесь не равно нулю и пустому тексту, только
            // пустому и FALSE.
            let is_found = match (&own, &wanted) {
                (Scalar::Blank, other) | (other, Scalar::Blank) => {
                    matches!(other, Scalar::Blank | Scalar::Logical(false))
                }
                _ => own.same(&wanted)?,
            };
            if is_found {
                return answer(eval, a, at + 1);
            }
            at += 2;
        }
        answer(eval, a, at)
    }),
    math!("TAN", f64::tan),
    plain("TRUE", 0, 0, |_, _| logical(true)),
    round!("TRUNC", numeric::round_down),
];

fn bad_number() -> Fault {
    Fault::new(
        "аргумент вне допустимой области",
        "an argument of the function has the wrong data type or is out of range",
    )
}

fn checked(value: f64) -> Out {
    if value.is_nan() {
        return Err(bad_number());
    }
    number(value)
}

fn gcd(mut a: f64, mut b: f64) -> f64 {
    while b > 0.0 {
        (a, b) = (b, a % b);
    }
    a
}

fn multiple(eval: &mut Eval<'_>, a: &[Option<Node>], of: fn(f64, f64) -> f64) -> Out {
    let (Some(value), step) = (a.number(0, eval)?, a.number_or(1, eval, 1.0)?) else {
        return blank();
    };
    if step == 0.0 {
        return number(0.0);
    }
    // 0,7 / 0,1 чуть меньше семи: пятнадцать знаков возвращают целое.
    let ratio = numeric::round15(value / step);
    number(numeric::round15(of(ratio, 1.0) * step))
}

/// Ответ ветви. Ветвь может вернуть и таблицу.
fn answer(eval: &mut Eval<'_>, a: &[Option<Node>], at: usize) -> Out {
    match a.node(at) {
        Some(node) => match eval.eval(node)? {
            Val::Table(rel) => Ok(Val::Table(rel)),
            value => Ok(value),
        },
        None => blank(),
    }
}

fn branch(eval: &mut Eval<'_>, a: &[Option<Node>]) -> Out {
    let at = if a.value(0, eval)?.logical()? { 1 } else { 2 };
    answer(eval, a, at)
}
