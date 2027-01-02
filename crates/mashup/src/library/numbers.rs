use super::{Arguments, Row};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::number;
use crate::value::{Cell, Value};

macro_rules! math {
    ($name:literal, $function:expr) => {
        ($name, 1, 2, |_, a| {
            if !a.has(0) {
                return Ok(Value::Null);
            }
            let function: fn(f64) -> f64 = $function;
            Ok(Value::Number(function(a.number(0)?)))
        })
    };
}

macro_rules! round {
    ($name:literal, $mode:literal) => {
        ($name, 1, 2, |_, a| {
            if !a.has(0) {
                return Ok(Value::Null);
            }
            let digits = a.number_or(1, 0.0)? as i32;
            Ok(Value::Number(rounded(a.number(0)?, digits, $mode)))
        })
    };
}

macro_rules! bits {
    ($name:literal, $function:expr) => {
        ($name, 2, 2, |_, a| {
            if !a.has(0) || !a.has(1) {
                return Ok(Value::Null);
            }
            let function: fn(i64, i64) -> i64 = $function;
            Ok(Value::Number(
                function(a.number(0)? as i64, a.number(1)? as i64) as f64,
            ))
        })
    };
}

pub(super) const TABLE: &[Row] = &[
    math!("Number.Abs", f64::abs),
    math!("Number.Acos", f64::acos),
    math!("Number.Asin", f64::asin),
    math!("Number.Atan", f64::atan),
    ("Number.Atan2", 2, 2, |_, a| {
        pair(a, |y, x| Ok(f64::atan2(y, x)))
    }),
    bits!("Number.BitwiseAnd", |a, b| a & b),
    ("Number.BitwiseNot", 1, 1, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        Ok(Value::Number(!(a.number(0)? as i64) as f64))
    }),
    bits!("Number.BitwiseOr", |a, b| a | b),
    bits!("Number.BitwiseShiftLeft", |a, b| {
        a.checked_shl(b.clamp(0, 64) as u32).unwrap_or(0)
    }),
    bits!("Number.BitwiseShiftRight", |a, b| {
        a.checked_shr(b.clamp(0, 64) as u32).unwrap_or(0)
    }),
    bits!("Number.BitwiseXor", |a, b| a ^ b),
    ("Number.Combinations", 2, 2, |_, a| {
        pair(a, |n, k| {
            counts(n, k)?;
            let k = k.min(n - k);
            let mut total = 1.0;
            let mut at = 0.0;
            while at < k {
                total = total * (n - at) / (at + 1.0);
                at += 1.0;
            }
            Ok(total.round())
        })
    }),
    math!("Number.Cos", f64::cos),
    math!("Number.Cosh", f64::cosh),
    math!("Number.Exp", f64::exp),
    ("Number.Factorial", 1, 1, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let number = a.number(0)?;
        counts(number, 0.0)?;
        let most = number.min(171.0) as u32;
        Ok(Value::Number((2..=most).map(f64::from).product()))
    }),
    ("Number.IntegerDivide", 2, 3, |_, a| {
        pair(a, |x, y| Ok((x / y).trunc()))
    }),
    ("Number.IsEven", 1, 1, |_, a| {
        Ok(Value::Logical(a.number(0)? % 2.0 == 0.0))
    }),
    ("Number.IsNaN", 1, 1, |_, a| {
        Ok(Value::Logical(a.number(0)?.is_nan()))
    }),
    ("Number.IsOdd", 1, 1, |_, a| {
        Ok(Value::Logical(a.number(0)?.abs() % 2.0 == 1.0))
    }),
    math!("Number.Ln", f64::ln),
    ("Number.Log", 1, 2, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let number = a.number(0)?;
        Ok(Value::Number(if a.has(1) {
            number.ln() / a.number(1)?.ln()
        } else {
            number.ln()
        }))
    }),
    math!("Number.Log10", f64::log10),
    // Знак остатка совпадает со знаком делимого, как в .NET.
    ("Number.Mod", 2, 3, |_, a| pair(a, |x, y| Ok(x % y))),
    ("Number.Permutations", 2, 2, |_, a| {
        pair(a, |n, k| {
            counts(n, k)?;
            let mut total = 1.0;
            let mut at = 0.0;
            while at < k {
                total *= n - at;
                at += 1.0;
            }
            Ok(total)
        })
    }),
    ("Number.Power", 2, 2, |_, a| pair(a, |x, y| Ok(x.powf(y)))),
    ("Number.Random", 0, 0, |e, _| {
        Ok(Value::Number(e.host.random()))
    }),
    ("Number.RandomBetween", 2, 2, |e, a| {
        let (low, high) = (a.number(0)?, a.number(1)?);
        Ok(Value::Number(low + (high - low) * e.host.random()))
    }),
    ("Number.Round", 1, 3, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let digits = a.number_or(1, 0.0)? as i32;
        Ok(Value::Number(rounded(
            a.number(0)?,
            digits,
            a.number_or(2, 4.0)?,
        )))
    }),
    round!("Number.RoundAwayFromZero", 5.0),
    round!("Number.RoundDown", 6.0),
    round!("Number.RoundTowardZero", 7.0),
    round!("Number.RoundUp", 8.0),
    ("Number.Sign", 1, 1, |_, a| {
        if !a.has(0) {
            return Ok(Value::Null);
        }
        let number = a.number(0)?;
        Ok(Value::Number(if number == 0.0 {
            0.0
        } else {
            number.signum()
        }))
    }),
    math!("Number.Sin", f64::sin),
    math!("Number.Sinh", f64::sinh),
    math!("Number.Sqrt", f64::sqrt),
    math!("Number.Tan", f64::tan),
    math!("Number.Tanh", f64::tanh),
    ("Number.ToText", 1, 3, to_text),
];

fn pair(a: &[Value], function: impl Fn(f64, f64) -> Result<f64, Fault>) -> Cell {
    if !a.has(0) || !a.has(1) {
        return Ok(Value::Null);
    }
    Ok(Value::Number(function(a.number(0)?, a.number(1)?)?))
}

fn counts(n: f64, k: f64) -> Result<(), Fault> {
    if n >= 0.0 && k >= 0.0 && n.fract() == 0.0 && k.fract() == 0.0 && k <= 1e7 {
        return Ok(());
    }
    Err(Fault::expression(
        "нужны целые неотрицательные числа",
        "non-negative integers are required",
    ))
}

/// Режимы 0–4 — `RoundingMode`, остальные — отдельные функции округления
/// всего числа, а не только половины.
pub(super) fn rounded(value: f64, digits: i32, mode: f64) -> f64 {
    let half = |up: fn(f64) -> f64| {
        move |own: f64| {
            if (own.abs().fract() - 0.5).abs() < 1e-9 {
                up(own)
            } else {
                own.round()
            }
        }
    };
    match mode as i32 {
        0 => number::round(value, digits, half(f64::ceil)),
        1 => number::round(value, digits, half(f64::floor)),
        2 => number::round(value, digits, f64::round),
        3 => number::round(value, digits, half(f64::trunc)),
        5 => number::round(value, digits, |own| {
            if own < 0.0 { own.floor() } else { own.ceil() }
        }),
        6 => number::round(value, digits, f64::floor),
        7 => number::round(value, digits, f64::trunc),
        8 => number::round(value, digits, f64::ceil),
        _ => number::round(value, digits, f64::round_ties_even),
    }
}

fn to_text(eval: &mut Eval<'_>, a: &[Value]) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    let culture = a.culture(2, eval)?;
    let pattern = if a.has(1) {
        a.text(1)?.clone()
    } else {
        "".into()
    };
    number::format(a.number(0)?, &pattern, culture)
        .map(Value::text)
        .ok_or_else(|| {
            Fault::expression(
                format!("числовой формат {pattern} не подходит"),
                format!("the number format {pattern} is invalid"),
            )
        })
}
