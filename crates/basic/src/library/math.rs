//! Математика и случайные числа.

use super::{Arguments, Function, deep, plain};
use crate::fault::Fault;
use crate::machine::{Break, Machine};
use crate::value::{CENTS, Rules, Value};

type Output = Result<Value, Fault>;

pub(super) static TABLE: &[Function] = &[
    plain("abs", &["number"], 1, absolute),
    plain("atn", &["number"], 1, |rules, own| {
        real(rules, own, f64::atan)
    }),
    plain("cos", &["number"], 1, |rules, own| {
        real(rules, own, f64::cos)
    }),
    plain("exp", &["number"], 1, |rules, own| {
        real(rules, own, f64::exp)
    }),
    plain("log", &["number"], 1, |rules, own| {
        real(rules, own, f64::ln)
    }),
    deep("randomize", &["number"], 0, randomize),
    deep("rnd", &["number"], 0, random),
    plain("round", &["number", "numdigitsafterdecimal"], 1, round),
    plain("sgn", &["number"], 1, |rules, own| {
        let own = Arguments::new(rules, own).number(0)?;
        Ok(Value::Integer(i16::from(own > 0.0) - i16::from(own < 0.0)))
    }),
    plain("sin", &["number"], 1, |rules, own| {
        real(rules, own, f64::sin)
    }),
    plain("sqr", &["number"], 1, |rules, own| {
        real(rules, own, f64::sqrt)
    }),
    plain("tan", &["number"], 1, |rules, own| {
        real(rules, own, f64::tan)
    }),
];

fn real(rules: Rules, own: &[Value], work: fn(f64) -> f64) -> Output {
    let own = work(Arguments::new(rules, own).number(0)?);
    if own.is_infinite() && own > 0.0 {
        return Err(Fault::OVERFLOW);
    }
    // Корень из отрицательного и логарифм нуля.
    own.is_finite()
        .then_some(Value::Double(own))
        .ok_or(Fault::ARGUMENT)
}

fn absolute(rules: Rules, own: &[Value]) -> Output {
    Ok(match &own[0] {
        Value::Null => Value::Null,
        Value::Single(own) => Value::Single(own.abs()),
        Value::Date(own) => Value::Date(own.abs()),
        Value::Currency(own) => Value::Currency(own.checked_abs().ok_or(Fault::OVERFLOW)?),
        Value::Huge(own) => Value::Huge(own.checked_abs().ok_or(Fault::OVERFLOW)?),
        Value::Long(own) => Value::Long(own.checked_abs().ok_or(Fault::OVERFLOW)?),
        Value::Empty | Value::Boolean(_) | Value::Byte(_) | Value::Integer(_) => {
            Value::whole_number(own[0].whole()?.abs())
        }
        other => Value::Double(other.number_in(rules.locale)?.abs()),
    })
}

/// Округление к чётному, как в VBA, а не как в формуле листа.
fn round(rules: Rules, own: &[Value]) -> Output {
    let arguments = Arguments::new(rules, own);
    if arguments.is_null(0) {
        return Ok(Value::Null);
    }
    let places = arguments.long_or(1, 0)?;
    if !(0..=22).contains(&places) {
        return Err(Fault::ARGUMENT);
    }
    if let Value::Currency(own) = own[0] {
        let step = CENTS / 10_i64.pow(places.min(4) as u32);
        let (whole, rest) = (own.div_euclid(step), own.rem_euclid(step));
        let is_up = rest * 2 > step || (rest * 2 == step && whole % 2 != 0);
        return Ok(Value::Currency((whole + i64::from(is_up)) * step));
    }
    let value = arguments.number(0)?;
    let scale = 10_f64.powi(places);
    let scaled = value * scale;
    // 2.675 * 100 — это 267.49999999999997: половина ищется с запасом на
    // последний знак.
    let near = (scaled * 2.0).round() / 2.0;
    let scaled = if (scaled - near).abs() < scaled.abs() * 1e-15 {
        near
    } else {
        scaled
    };
    let output = scaled.round_ties_even() / scale;
    Ok(match &own[0] {
        own @ (Value::Byte(_) | Value::Integer(_) | Value::Long(_) | Value::Huge(_)) => own.clone(),
        Value::Single(_) => Value::Single(output as f32),
        _ if output.is_finite() => Value::Double(output),
        _ => Value::Double(value),
    })
}

/// Тот же генератор, что в Office: последовательности совпадают.
fn random(machine: &mut Machine<'_>, own: &[Value]) -> Result<Value, Break> {
    let seed = match own.first() {
        None | Some(Value::Missing) => 1.0,
        Some(own) => own.number_in(machine.locale)? as f32,
    };
    if seed < 0.0 {
        let bits = seed.to_bits();
        machine.random = bits.wrapping_add(bits >> 24) & 0xFF_FFFF;
    }
    if seed != 0.0 {
        let next = machine
            .random
            .wrapping_mul(0x43FD_43FD)
            .wrapping_add(0xC3_9EC3);
        machine.random = next & 0xFF_FFFF;
    }
    Ok(Value::Single(machine.random as f32 / 16_777_216.0))
}

fn randomize(machine: &mut Machine<'_>, own: &[Value]) -> Result<Value, Break> {
    let seed = match own.first() {
        None | Some(Value::Missing) => machine.host.now().fract() * 86_400.0,
        Some(own) => own.number_in(machine.locale)?,
    };
    let high = (seed.to_bits() >> 32) as u32;
    let mixed = (high & 0xFFFF) ^ (high >> 16);
    machine.random = (mixed << 8 | machine.random & 0xFF) & 0xFF_FFFF;
    Ok(Value::Empty)
}
