//! Сведения о значениях.

use super::{Arguments, Function, plain, raw};
use crate::fault::Fault;
use crate::value::{Object, Rules, Value, parse_date};

type Output = Result<Value, Fault>;

pub(super) static TABLE: &[Function] = &[
    plain("erl", &[], 0, |_, _| Ok(Value::Long(0))),
    raw("isarray", &["varname"], 1, |_, own| {
        Ok(is(matches!(own, [Value::Array(_), ..])))
    }),
    plain("isdate", &["expression"], 1, |rules, own| {
        Ok(is(match &own[0] {
            Value::Date(_) => true,
            Value::Text(own) => parse_date(own, rules.locale.is_american()).is_some(),
            _ => false,
        }))
    }),
    raw("isempty", &["expression"], 1, |_, own| {
        Ok(is(matches!(own, [Value::Empty, ..])))
    }),
    raw("iserror", &["expression"], 1, |_, own| {
        Ok(is(matches!(own, [Value::Error(_), ..])))
    }),
    raw("ismissing", &["argname"], 1, |_, own| {
        Ok(is(matches!(own, [] | [Value::Missing, ..])))
    }),
    raw("isnull", &["expression"], 1, |_, own| {
        Ok(is(matches!(own, [Value::Null, ..])))
    }),
    plain("isnumeric", &["expression"], 1, |rules, own| {
        Ok(is(match &own[0] {
            Value::Null | Value::Date(_) | Value::Error(_) => false,
            own => own.number_in(rules.locale).is_ok(),
        }))
    }),
    raw("isobject", &["identifier"], 1, |_, own| {
        Ok(is(matches!(own, [Value::Object(_), ..])))
    }),
    raw("lbound", &["arrayname", "dimension"], 1, |rules, own| {
        bound(rules, own, |own| own.0)
    }),
    plain("qbcolor", &["color"], 1, |rules, own| {
        const COLORS: [i32; 16] = [
            0, 0x80_0000, 0x8000, 0x80_8000, 0x80, 0x80_0080, 0x8080, 0xC0_C0C0, 0x80_8080,
            0xFF_0000, 0xFF00, 0xFF_FF00, 0xFF, 0xFF_00FF, 0xFFFF, 0xFF_FFFF,
        ];
        let at = Arguments::new(rules, own).size(0)?;
        COLORS
            .get(at)
            .copied()
            .map(Value::Long)
            .ok_or(Fault::ARGUMENT)
    }),
    plain("rgb", &["red", "green", "blue"], 3, |rules, own| {
        let own = Arguments::new(rules, own);
        let part = |at| Ok::<_, Fault>(own.size(at)?.min(255) as i32);
        Ok(Value::Long(part(0)? | part(1)? << 8 | part(2)? << 16))
    }),
    raw("typename", &["varname"], 1, |_, own| {
        Ok(Value::text(own.first().ok_or(Fault::OPTIONAL)?.type_name()))
    }),
    raw("ubound", &["arrayname", "dimension"], 1, |rules, own| {
        bound(rules, own, |own| own.1)
    }),
    raw("vartype", &["varname"], 1, |_, own| {
        Ok(Value::Long(
            own.first().ok_or(Fault::OPTIONAL)?.type_number(),
        ))
    }),
];

fn is(own: bool) -> Value {
    Value::Boolean(own)
}

fn bound(rules: Rules, own: &[Value], side: fn((i32, i32)) -> i32) -> Output {
    let arguments = Arguments::new(rules, own);
    let at = usize::try_from(arguments.long_or(1, 1)? - 1).map_err(|_| Fault::SUBSCRIPT)?;
    match arguments.value(0)? {
        Value::Array(own) => {
            let own = own.bounds().get(at).ok_or(Fault::SUBSCRIPT)?;
            Ok(Value::Long(side(*own)))
        }
        Value::Object(Object::Nothing) => Err(Fault::OBJECT),
        _ => Err(Fault::TYPE),
    }
}
