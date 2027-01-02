//! Системы счисления, биты, функции ошибок и Бесселя.

use super::Row;
use crate::coerce;
use crate::eval::Call;
use crate::numeric::{bessel, special};
use crate::value::{ErrorKind, Value};

type Output = Result<Value, ErrorKind>;

pub(super) const TABLE: &[Row] = &[
    ("BIN2DEC", "s", |c| to_decimal(c, 2)),
    ("OCT2DEC", "s", |c| to_decimal(c, 8)),
    ("HEX2DEC", "s", |c| to_decimal(c, 16)),
    ("DEC2BIN", "ss?", |c| from_decimal(c, 2)),
    ("DEC2OCT", "ss?", |c| from_decimal(c, 8)),
    ("DEC2HEX", "ss?", |c| from_decimal(c, 16)),
    ("BIN2OCT", "ss?", |c| convert(c, 2, 8)),
    ("BIN2HEX", "ss?", |c| convert(c, 2, 16)),
    ("OCT2BIN", "ss?", |c| convert(c, 8, 2)),
    ("OCT2HEX", "ss?", |c| convert(c, 8, 16)),
    ("HEX2BIN", "ss?", |c| convert(c, 16, 2)),
    ("HEX2OCT", "ss?", |c| convert(c, 16, 8)),
    ("BITAND", "ss", |c| bits(c, |a, b| a & b)),
    ("BITOR", "ss", |c| bits(c, |a, b| a | b)),
    ("BITXOR", "ss", |c| bits(c, |a, b| a ^ b)),
    ("BITLSHIFT", "ss", |c| shift(c, 1)),
    ("BITRSHIFT", "ss", |c| shift(c, -1)),
    ("DELTA", "ss?", |c| {
        let same = c.number(0)? == c.number_or(1, 0.0)?;
        Ok(Value::Number(f64::from(u8::from(same))))
    }),
    ("GESTEP", "ss?", |c| {
        let reached = c.number(0)? >= c.number_or(1, 0.0)?;
        Ok(Value::Number(f64::from(u8::from(reached))))
    }),
    ("ERF", "ss?", |c| {
        let low = special::erf(c.number(0)?);
        Ok(Value::number(if c.is_missing(1) {
            low
        } else {
            special::erf(c.number(1)?) - low
        }))
    }),
    ("ERF.PRECISE", "s", |c| {
        Ok(Value::number(special::erf(c.number(0)?)))
    }),
    ("ERFC", "s", |c| {
        Ok(Value::number(special::erfc(c.number(0)?)))
    }),
    ("ERFC.PRECISE", "s", |c| {
        Ok(Value::number(special::erfc(c.number(0)?)))
    }),
    ("BESSELI", "ss", |c| bessel(c, bessel::i, false)),
    ("BESSELJ", "ss", |c| bessel(c, bessel::excel_j, false)),
    ("BESSELK", "ss", |c| bessel(c, bessel::k, true)),
    ("BESSELY", "ss", |c| bessel(c, bessel::y, true)),
];

/// Границы чисел со знаком в десяти разрядах: половина полного диапазона.
fn half_range(radix: u32) -> i64 {
    match radix {
        2 => 1 << 9,
        8 => 1 << 29,
        _ => 1 << 39,
    }
}

fn read(call: &mut Call<'_, '_>, radix: u32) -> Result<i64, ErrorKind> {
    if matches!(call.raw(0), Value::Bool(_)) {
        return Err(ErrorKind::Value);
    }
    let text = call.text(0)?;
    if text.is_empty() {
        return Ok(0);
    }
    if text.len() > 10 {
        return Err(ErrorKind::Num);
    }
    let value = i64::from_str_radix(&text, radix).map_err(|_| ErrorKind::Num)?;
    if value < 0 || text.starts_with('+') {
        return Err(ErrorKind::Num);
    }
    let half = half_range(radix);
    // Старший разряд из десяти хранит знак.
    Ok(if value >= half {
        value - 2 * half
    } else {
        value
    })
}

fn write(call: &mut Call<'_, '_>, value: i64, radix: u32) -> Output {
    let half = half_range(radix);
    if !(-half..half).contains(&value) {
        return Err(ErrorKind::Num);
    }
    let unsigned = if value < 0 { value + 2 * half } else { value };
    let mut text = match radix {
        2 => format!("{unsigned:b}"),
        8 => format!("{unsigned:o}"),
        _ => format!("{unsigned:X}"),
    };
    if value >= 0 && !call.is_missing(1) {
        let places = call.integer(1)?;
        if !(1..=10).contains(&places) || text.len() > places as usize {
            return Err(ErrorKind::Num);
        }
        text = format!("{text:0>width$}", width = places as usize);
    }
    Ok(Value::from(text))
}

fn to_decimal(call: &mut Call<'_, '_>, radix: u32) -> Output {
    Ok(Value::Number(read(call, radix)? as f64))
}

fn from_decimal(call: &mut Call<'_, '_>, radix: u32) -> Output {
    if matches!(call.raw(0), Value::Bool(_)) {
        return Err(ErrorKind::Value);
    }
    let value = call.number(0)?.trunc();
    if value.abs() > 1e12 {
        return Err(ErrorKind::Num);
    }
    write(call, value as i64, radix)
}

fn convert(call: &mut Call<'_, '_>, from: u32, to: u32) -> Output {
    let value = read(call, from)?;
    write(call, value, to)
}

const MAX_BITS: f64 = 281_474_976_710_655.0;

fn bit_number(call: &mut Call<'_, '_>, index: usize) -> Result<u64, ErrorKind> {
    let value = call.number(index)?;
    if !(0.0..=MAX_BITS).contains(&value) || value.fract() != 0.0 {
        return Err(ErrorKind::Num);
    }
    Ok(value as u64)
}

fn bits(call: &mut Call<'_, '_>, combine: fn(u64, u64) -> u64) -> Output {
    Ok(Value::Number(
        combine(bit_number(call, 0)?, bit_number(call, 1)?) as f64,
    ))
}

fn shift(call: &mut Call<'_, '_>, direction: i64) -> Output {
    let value = bit_number(call, 0)?;
    let amount = call.integer(1)? * direction;
    if amount.abs() > 53 {
        return Err(ErrorKind::Num);
    }
    let result = if amount >= 0 {
        u128::from(value) << amount
    } else {
        u128::from(value) >> -amount
    };
    if result as f64 > MAX_BITS {
        return Err(ErrorKind::Num);
    }
    Ok(Value::Number(result as f64))
}

fn bessel(call: &mut Call<'_, '_>, function: fn(f64, f64) -> f64, positive: bool) -> Output {
    if matches!(call.raw(0), Value::Bool(_)) || matches!(call.raw(1), Value::Bool(_)) {
        return Err(ErrorKind::Value);
    }
    let (x, n) = (call.number(0)?, call.number(1)?.trunc());
    if !(0.0..=1e5).contains(&n) || x.abs() > 1e5 || (positive && x <= 0.0) {
        return Err(ErrorKind::Num);
    }
    let value = function(n, x);
    // Погрешность интеграла около нуля не должна выглядеть значением.
    Ok(Value::number(
        if value.abs() < 1e-15 && coerce::same_number(x, 0.0) {
            0.0
        } else {
            value
        },
    ))
}
