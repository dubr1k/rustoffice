//! Преобразования.

use super::{Arguments, Function, plain};
use crate::fault::Fault;
use crate::value::{CENTS, Kind, Rules, Value};

type Output = Result<Value, Fault>;

pub(super) static TABLE: &[Function] = &[
    plain("cbool", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Boolean)
    }),
    plain("cbyte", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Byte)
    }),
    plain("ccur", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Currency)
    }),
    plain("cdate", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Date)
    }),
    plain("cdbl", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Double)
    }),
    plain("cdec", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Double)
    }),
    plain("cint", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Integer)
    }),
    plain("clng", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Long)
    }),
    plain("clnglng", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Huge)
    }),
    plain("clngptr", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Huge)
    }),
    plain("csng", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Single)
    }),
    plain("cstr", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Text)
    }),
    plain("cvar", &["expression"], 1, |_, own| Ok(own[0].clone())),
    plain("cvdate", &["expression"], 1, |rules, own| {
        to(rules, own, &Kind::Date)
    }),
    plain("cverr", &["expression"], 1, |rules, own| {
        Ok(Value::Error(Arguments::new(rules, own).long(0)?))
    }),
    plain("error", &["errornumber"], 1, |rules, own| {
        use ro_i18n::Localize as _;
        let fault = Fault::of(Arguments::new(rules, own).long(0)?);
        Ok(Value::text(fault.localize(rules.locale.language)))
    }),
    plain("fix", &["number"], 1, |rules, own| {
        cut(rules, own, f64::trunc)
    }),
    plain("hex", &["number"], 1, |rules, own| {
        digits(
            rules,
            own,
            |own| format!("{own:X}"),
            |own| format!("{own:X}"),
        )
    }),
    plain("int", &["number"], 1, |rules, own| {
        cut(rules, own, f64::floor)
    }),
    plain("oct", &["number"], 1, |rules, own| {
        digits(
            rules,
            own,
            |own| format!("{own:o}"),
            |own| format!("{own:o}"),
        )
    }),
    plain("str", &["number"], 1, text),
    plain("val", &["string"], 1, leading),
];

fn to(rules: Rules, own: &[Value], kind: &Kind) -> Output {
    match &own[0] {
        Value::Null => Err(Fault::NULL),
        own => own.clone().coerce(kind, rules.locale),
    }
}

/// `Int` и `Fix`: тип числа сохраняется.
fn cut(rules: Rules, own: &[Value], change: fn(f64) -> f64) -> Output {
    Ok(match &own[0] {
        Value::Null => Value::Null,
        Value::Empty => Value::Integer(0),
        Value::Single(own) => Value::Single(change(f64::from(*own)) as f32),
        Value::Date(own) => Value::Date(change(*own)),
        Value::Currency(own) => {
            let whole = change(*own as f64 / CENTS as f64) as i64;
            Value::Currency(whole.checked_mul(CENTS).ok_or(Fault::OVERFLOW)?)
        }
        Value::Boolean(_) => Value::Integer(own[0].whole()? as i16),
        own @ (Value::Byte(_) | Value::Integer(_) | Value::Long(_) | Value::Huge(_)) => own.clone(),
        other => Value::Double(change(other.number_in(rules.locale)?)),
    })
}

/// Отрицательное число пишется дополнением своей ширины.
fn digits(
    rules: Rules,
    own: &[Value],
    short: fn(u16) -> String,
    long: fn(u64) -> String,
) -> Output {
    Ok(Value::text(match &own[0] {
        Value::Null => return Ok(Value::Null),
        Value::Integer(own) => short(own.cast_unsigned()),
        Value::Huge(own) => long(own.cast_unsigned()),
        own => {
            let own = own.long(rules.locale)?;
            long(u64::from(own.cast_unsigned()))
        }
    }))
}

/// `Str`: перед неотрицательным числом пробел, разделитель всегда точка.
fn text(rules: Rules, own: &[Value]) -> Output {
    if matches!(own[0], Value::Null) {
        return Ok(Value::Null);
    }
    let value = match &own[0] {
        own @ Value::Text(_) => Value::Double(own.number_in(rules.locale)?),
        own => own.clone(),
    };
    let english = crate::Locale {
        language: ro_i18n::Language::English,
    };
    let text = value.to_text(english)?;
    // Ноль перед точкой Str опускает: « .5».
    let text = match text.strip_prefix("-0.") {
        Some(rest) => format!("-.{rest}"),
        None => match text.strip_prefix("0.") {
            Some(rest) => format!(".{rest}"),
            None => text.to_string(),
        },
    };
    let gap = if text.starts_with('-') { "" } else { " " };
    Ok(Value::text(format!("{gap}{text}")))
}

/// `Val`: число в начале строки, разделитель всегда точка.
fn leading(rules: Rules, own: &[Value]) -> Output {
    let text = Arguments::new(rules, own).text(0)?;
    // Пробелы внутри числа не мешают.
    let text: String = text.chars().filter(|own| !own.is_whitespace()).collect();
    let lower = text.to_ascii_lowercase();
    for (mark, radix) in [("&h", 16), ("&o", 8)] {
        if let Some(rest) = lower.strip_prefix(mark) {
            let size = rest.chars().take_while(|own| own.is_digit(radix)).count();
            let own = u32::from_str_radix(&rest[..size.min(11)], radix).unwrap_or_default();
            // Короткая запись со старшим битом отрицательна, как в коде.
            let own = match u16::try_from(own) {
                Ok(own) => f64::from(own.cast_signed()),
                Err(_) => f64::from(own.cast_signed()),
            };
            return Ok(Value::Double(own));
        }
    }
    let bytes = lower.as_bytes();
    let run = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let sign = usize::from(matches!(bytes.first(), Some(b'+' | b'-')));
    let mut end = run(sign);
    if bytes.get(end) == Some(&b'.') {
        end = run(end + 1);
    }
    if matches!(bytes.get(end), Some(b'e' | b'd')) {
        let from = end + 1 + usize::from(matches!(bytes.get(end + 1), Some(b'+' | b'-')));
        let to = run(from);
        if to > from {
            end = to;
        }
    }
    let own = lower[..end].replace('d', "e").parse().unwrap_or(0.0);
    let own: f64 = own;
    own.is_finite()
        .then_some(Value::Double(own))
        .ok_or(Fault::OVERFLOW)
}
