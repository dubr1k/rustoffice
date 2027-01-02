//! Преобразования между типами: `Number.From`, `Date.From`, `Value.Convert`.

use super::time_text::{self, Moment};
use super::{Arguments, Row, option};
use crate::culture::Culture;
use crate::eval::Eval;
use crate::fault::Fault;
use crate::kind::Base;
use crate::moment::{self, EXCEL_EPOCH, TICKS_PER_DAY};
use crate::number;
use crate::value::{Cell, Value};

pub(super) const TABLE: &[Row] = &[
    ("Binary.From", 1, 2, |_, a| to_binary(a.at(0))),
    ("Byte.From", 1, 3, |e, a| ranged(e, a, 0.0, 255.0)),
    ("Currency.From", 1, 3, |e, a| from(e, a, Base::Currency)),
    ("Date.From", 1, 2, |e, a| from(e, a, Base::Date)),
    ("Date.FromText", 1, 2, |e, a| from_text(e, a, Base::Date)),
    ("DateTime.From", 1, 2, |e, a| from(e, a, Base::DateTime)),
    ("DateTime.FromText", 1, 2, |e, a| {
        from_text(e, a, Base::DateTime)
    }),
    ("DateTimeZone.From", 1, 2, |e, a| {
        from(e, a, Base::DateTimeZone)
    }),
    ("DateTimeZone.FromText", 1, 2, |e, a| {
        from_text(e, a, Base::DateTimeZone)
    }),
    ("Decimal.From", 1, 2, |e, a| from(e, a, Base::Number)),
    ("Double.From", 1, 2, |e, a| from(e, a, Base::Number)),
    ("Duration.From", 1, 1, |e, a| from(e, a, Base::Duration)),
    ("Duration.FromText", 1, 1, |e, a| from(e, a, Base::Duration)),
    ("Guid.From", 1, 1, guid),
    ("Int16.From", 1, 3, |e, a| ranged(e, a, -32_768.0, 32_767.0)),
    ("Int32.From", 1, 3, |e, a| {
        ranged(e, a, -2_147_483_648.0, 2_147_483_647.0)
    }),
    ("Int64.From", 1, 3, |e, a| {
        ranged(e, a, -9.223_372_036_854_775e18, 9.223_372_036_854_775e18)
    }),
    ("Int8.From", 1, 3, |e, a| ranged(e, a, -128.0, 127.0)),
    ("Logical.From", 1, 1, |e, a| from(e, a, Base::Logical)),
    ("Logical.FromText", 1, 1, |e, a| from(e, a, Base::Logical)),
    ("Logical.ToText", 1, 1, |e, a| from(e, a, Base::Text)),
    ("Number.From", 1, 2, |e, a| from(e, a, Base::Number)),
    ("Number.FromText", 1, 2, |e, a| from(e, a, Base::Number)),
    ("Percentage.From", 1, 2, |e, a| from(e, a, Base::Number)),
    ("Single.From", 1, 2, |e, a| {
        Ok(match from(e, a, Base::Number)? {
            Value::Number(number) => Value::Number(f64::from(number as f32)),
            other => other,
        })
    }),
    ("Text.From", 1, 2, |e, a| from(e, a, Base::Text)),
    ("Time.From", 1, 2, |e, a| from(e, a, Base::Time)),
    ("Time.FromText", 1, 2, |e, a| from_text(e, a, Base::Time)),
];

fn from(eval: &mut Eval<'_>, a: &[Value], base: Base) -> Cell {
    let culture = a.culture(1, eval)?;
    convert(a.at(0), base, culture)
}

/// Целое с границами типа и способом округления.
fn ranged(eval: &mut Eval<'_>, a: &[Value], least: f64, most: f64) -> Cell {
    let culture = a.culture(1, eval)?;
    let Value::Number(number) = convert(a.at(0), Base::Number, culture)? else {
        return Ok(Value::Null);
    };
    let number = super::numbers::rounded(number, 0, a.number_or(2, 4.0)?);
    if !(least..=most).contains(&number) {
        return Err(Fault::expression(
            "число не помещается в целый тип",
            "the number is out of range of the integer type",
        ));
    }
    Ok(Value::Number(number))
}

/// Второй аргумент — регион или запись `[Format, Culture]`.
fn from_text(eval: &mut Eval<'_>, a: &[Value], base: Base) -> Cell {
    let options = a.at(1);
    let culture = match options {
        Value::Text(tag) => Culture::find(tag)?,
        _ => match option(options, "Culture")? {
            Some(Value::Text(tag)) => Culture::find(tag)?,
            _ => eval.culture,
        },
    };
    let value = a.at(0);
    if let (Some(Value::Text(pattern)), Value::Text(text)) = (option(options, "Format")?, value) {
        let found =
            time_text::parse_exact(text, pattern, culture).ok_or_else(|| unreadable(text, base))?;
        return moment_as(found, base).ok_or_else(|| unreadable(text, base));
    }
    convert(value, base, culture)
}

fn name(base: Base) -> (&'static str, &'static str) {
    match base {
        Base::Number | Base::Integer | Base::Currency | Base::Percentage => ("число", "Number"),
        Base::Date => ("дату", "Date"),
        Base::Time => ("время", "Time"),
        Base::DateTime => ("дату и время", "DateTime"),
        Base::DateTimeZone => ("дату и время с поясом", "DateTimeZone"),
        Base::Duration => ("промежуток", "Duration"),
        Base::Logical => ("логическое значение", "Logical"),
        _ => ("значение", "value"),
    }
}

fn unreadable(text: &str, base: Base) -> Fault {
    let (russian, english) = name(base);
    Fault::format(
        format!("не удалось прочитать {russian}: {text}"),
        format!("we couldn't parse the input as a {english} value: {text}"),
    )
    .with_detail(Value::text(text))
}

fn impossible(value: &Value, base: Base) -> Fault {
    let (russian, english) = name(base);
    Fault::expression(
        format!("тип {} нельзя превратить в {russian}", value.type_name()),
        format!(
            "we cannot convert a value of type {} to {english}",
            value.type_name()
        ),
    )
}

fn moment_as(found: Moment, base: Base) -> Option<Value> {
    let start = |day: i32| i64::from(day) * TICKS_PER_DAY;
    let time = found.time.unwrap_or(0);
    Some(match base {
        Base::Date => Value::Date(found.day?),
        Base::Time => Value::Time(match (found.time, found.day) {
            (Some(time), _) => time,
            (None, Some(_)) => 0,
            (None, None) => return None,
        }),
        Base::DateTime => Value::DateTime(start(found.day?) + time),
        _ => Value::DateTimeZone(start(found.day?) + time, found.offset.unwrap_or(0)),
    })
}

fn serial_moment(number: f64) -> Option<i64> {
    let ticks = number * TICKS_PER_DAY as f64;
    let total = ticks.round() + f64::from(EXCEL_EPOCH) * TICKS_PER_DAY as f64;
    let limit = (f64::from(moment::LAST_DAY) + 1.0) * TICKS_PER_DAY as f64;
    (0.0..limit)
        .contains(&total)
        .then(|| ticks.round() as i64 + i64::from(EXCEL_EPOCH) * TICKS_PER_DAY)
}

/// Серийный номер Excel для момента.
fn serial(ticks: i64) -> f64 {
    (ticks - i64::from(EXCEL_EPOCH) * TICKS_PER_DAY) as f64 / TICKS_PER_DAY as f64
}

pub(super) fn convert(value: &Value, base: Base, culture: &Culture) -> Cell {
    if value.is_null() || matches!(base, Base::Any | Base::AnyNonNull) {
        return Ok(value.clone());
    }
    match base {
        Base::Number | Base::Percentage => to_number(value, culture).map(Value::Number),
        Base::Integer => to_number(value, culture).map(|own| Value::Number(own.round_ties_even())),
        Base::Currency => to_number(value, culture)
            .map(|own| Value::Number(number::round(own, 4, f64::round_ties_even))),
        Base::Text => to_text(value, culture).map(Value::text),
        Base::Logical => to_logical(value),
        Base::Date | Base::Time | Base::DateTime | Base::DateTimeZone => {
            to_moment(value, base, culture)
        }
        Base::Duration => to_duration(value),
        Base::Binary => to_binary(value),
        _ if crate::kind::Kind::new(base).accepts(value) => Ok(value.clone()),
        _ => Err(impossible(value, base)),
    }
}

fn to_number(value: &Value, culture: &Culture) -> Result<f64, Fault> {
    Ok(match value {
        Value::Number(number) => *number,
        Value::Text(text) => {
            number::parse(text, culture).ok_or_else(|| unreadable(text, Base::Number))?
        }
        Value::Logical(value) => f64::from(u8::from(*value)),
        Value::Date(day) => f64::from(day - EXCEL_EPOCH),
        Value::DateTime(ticks) | Value::DateTimeZone(ticks, _) => serial(*ticks),
        Value::Time(ticks) | Value::Duration(ticks) => *ticks as f64 / TICKS_PER_DAY as f64,
        _ => return Err(impossible(value, Base::Number)),
    })
}

fn to_logical(value: &Value) -> Cell {
    Ok(Value::Logical(match value {
        Value::Logical(value) => *value,
        Value::Number(number) => *number != 0.0,
        Value::Text(text) if text.trim().eq_ignore_ascii_case("true") => true,
        Value::Text(text) if text.trim().eq_ignore_ascii_case("false") => false,
        Value::Text(text) => return Err(unreadable(text, Base::Logical)),
        _ => return Err(impossible(value, Base::Logical)),
    }))
}

fn to_moment(value: &Value, base: Base, culture: &Culture) -> Cell {
    let found = match value {
        Value::Text(text) => {
            return time_text::parse(text, culture)
                .and_then(|found| moment_as(found, base))
                .ok_or_else(|| unreadable(text, base));
        }
        Value::Number(number) if base == Base::Time && (0.0..1.0).contains(number) => Moment {
            time: Some(moment::days(*number)),
            ..Moment::default()
        },
        Value::Number(number) => {
            let ticks = serial_moment(*number).ok_or_else(|| {
                Fault::expression(
                    "число не соответствует дате",
                    "the number does not correspond to a date",
                )
            })?;
            split(ticks, None)
        }
        Value::Date(day) => Moment {
            day: Some(*day),
            ..Moment::default()
        },
        Value::Time(ticks) => Moment {
            // Время без даты относят к началу отсчёта Excel.
            day: Some(EXCEL_EPOCH),
            time: Some(*ticks),
            offset: None,
        },
        Value::DateTime(ticks) => split(*ticks, None),
        Value::DateTimeZone(ticks, offset) => split(*ticks, Some(*offset)),
        _ => return Err(impossible(value, base)),
    };
    if base == Base::Date && matches!(value, Value::Time(_)) {
        return Err(impossible(value, base));
    }
    moment_as(found, base).ok_or_else(|| impossible(value, base))
}

pub(super) fn split(ticks: i64, offset: Option<i32>) -> Moment {
    let (day, time) = moment::split_moment(ticks);
    Moment {
        day: Some(day),
        time: Some(time),
        offset,
    }
}

fn to_duration(value: &Value) -> Cell {
    Ok(Value::Duration(match value {
        Value::Duration(ticks) | Value::Time(ticks) => *ticks,
        Value::Number(number) => moment::days(*number),
        Value::Text(text) => {
            time_text::parse_duration(text).ok_or_else(|| unreadable(text, Base::Duration))?
        }
        _ => return Err(impossible(value, Base::Duration)),
    }))
}

fn to_binary(value: &Value) -> Cell {
    match value {
        Value::Null | Value::Binary(_) => Ok(value.clone()),
        Value::Text(text) => ro_codecs::base64::decode(text)
            .map(|bytes| Value::Binary(bytes.into()))
            .ok_or_else(|| unreadable(text, Base::Binary)),
        _ => Err(impossible(value, Base::Binary)),
    }
}

pub(super) fn to_text(value: &Value, culture: &Culture) -> Result<String, Fault> {
    let date = |found: Moment, pattern: &str| {
        time_text::format(found, pattern, culture).unwrap_or_default()
    };
    Ok(match value {
        Value::Text(text) => text.to_string(),
        Value::Number(number) => number::localized(*number, culture),
        Value::Logical(value) => value.to_string(),
        Value::Date(day) => date(
            Moment {
                day: Some(*day),
                ..Moment::default()
            },
            "d",
        ),
        Value::Time(ticks) => date(
            Moment {
                time: Some(*ticks),
                day: Some(0),
                offset: None,
            },
            "t",
        ),
        Value::DateTime(ticks) => date(split(*ticks, None), "G"),
        Value::DateTimeZone(ticks, offset) => {
            let found = split(*ticks, Some(*offset));
            format!("{} {}", date(found, "G"), date(found, "zzz"))
        }
        Value::Duration(ticks) => time_text::duration_text(*ticks),
        Value::Binary(bytes) => {
            let mut output = String::new();
            ro_codecs::base64::encode(bytes, &mut output);
            output
        }
        _ => {
            return Err(Fault::expression(
                format!("тип {} нельзя превратить в текст", value.type_name()),
                format!(
                    "we cannot convert a value of type {} to text",
                    value.type_name()
                ),
            ));
        }
    })
}

fn guid(_: &mut Eval<'_>, a: &[Value]) -> Cell {
    if !a.has(0) {
        return Ok(Value::Null);
    }
    let text = a.text(0)?;
    let plain: String = text
        .trim()
        .trim_start_matches(['{', '('])
        .trim_end_matches(['}', ')'])
        .replace('-', "")
        .to_lowercase();
    if plain.len() != 32 || !plain.bytes().all(|own| own.is_ascii_hexdigit()) {
        return Err(Fault::format(
            format!("не удалось прочитать GUID: {text}"),
            format!("the GUID format is invalid: {text}"),
        ));
    }
    Ok(Value::text(format!(
        "{}-{}-{}-{}-{}",
        &plain[..8],
        &plain[8..12],
        &plain[12..16],
        &plain[16..20],
        &plain[20..]
    )))
}
