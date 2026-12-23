//! Выбор, окна и вызов по имени.

use std::rc::Rc;

use super::{Arguments, Function, deep, plain, raw};
use crate::fault::Fault;
use crate::host::{InputBox, MessageBox};
use crate::machine::{Break, Machine, Passed};
use crate::value::{Array, Kind, Rules, Text, Value};

pub(super) static TABLE: &[Function] = &[
    raw("array", &["..."], 0, |_, own| {
        Ok(Value::Array(Rc::new(Array::list(
            Kind::Variant,
            0,
            own.to_vec(),
        ))))
    }),
    deep("beep", &[], 0, |_, _| Ok(Value::Empty)),
    deep(
        "callbyname",
        &["object", "procname", "calltype", "..."],
        3,
        call_by_name,
    ),
    raw("choose", &["index", "..."], 2, |rules, own| {
        let at = usize::try_from(Arguments::new(rules, own).long(0)?).ok();
        Ok(at
            .filter(|at| *at > 0)
            .and_then(|at| own.get(at))
            .cloned()
            .unwrap_or(Value::Null))
    }),
    deep(
        "createobject",
        &["class", "servername"],
        1,
        |machine, own| {
            let class = own
                .first()
                .ok_or(Fault::OPTIONAL)?
                .to_text(machine.locale)?;
            machine.create(&class)
        },
    ),
    deep("doevents", &[], 0, |machine, _| {
        machine.breathe()?;
        Ok(Value::Integer(0))
    }),
    raw(
        "iif",
        &["expression", "truepart", "falsepart"],
        3,
        |rules, own| {
            let [is_true, yes, no] = own else {
                return Err(Fault::COUNT);
            };
            let is_true = !matches!(is_true, Value::Null) && is_true.truth(rules.locale)?;
            Ok(if is_true { yes } else { no }.clone())
        },
    ),
    deep(
        "inputbox",
        &[
            "prompt", "title", "default", "xpos", "ypos", "helpfile", "context",
        ],
        1,
        input,
    ),
    deep("load", &["object"], 1, crate::machine::load),
    deep(
        "msgbox",
        &["prompt", "buttons", "title", "helpfile", "context"],
        1,
        message,
    ),
    plain(
        "partition",
        &["number", "start", "stop", "interval"],
        4,
        partition,
    ),
    deep("unload", &["object"], 1, crate::machine::unload),
    raw("switch", &["..."], 2, |rules, own| {
        for pair in own.chunks(2) {
            let [is_true, value] = pair else {
                return Err(Fault::COUNT);
            };
            if !matches!(is_true, Value::Null) && is_true.truth(rules.locale)? {
                return Ok(value.clone());
            }
        }
        Ok(Value::Null)
    }),
];

/// Текст необязательного аргумента.
fn text(machine: &mut Machine<'_>, own: &[Value], at: usize) -> Result<Option<Text>, Break> {
    match own.get(at) {
        None | Some(Value::Missing) => Ok(None),
        Some(own) => {
            let own = machine.plain(own.clone())?;
            Ok(Some(own.to_text(machine.locale)?))
        }
    }
}

fn message(machine: &mut Machine<'_>, own: &[Value]) -> Result<Value, Break> {
    let message = MessageBox {
        text: text(machine, own, 0)?.ok_or(Fault::OPTIONAL)?.to_string(),
        title: text(machine, own, 2)?.map(|own| own.to_string()),
        style: match own.get(1) {
            None | Some(Value::Missing) => 0,
            Some(own) => own.long(machine.locale)?,
        },
    };
    Ok(Value::Long(machine.paused(|host| host.message(&message))))
}

fn input(machine: &mut Machine<'_>, own: &[Value]) -> Result<Value, Break> {
    let input = InputBox {
        text: text(machine, own, 0)?.ok_or(Fault::OPTIONAL)?.to_string(),
        title: text(machine, own, 1)?.map(|own| own.to_string()),
        value: text(machine, own, 2)?.map_or(String::new(), |own| own.to_string()),
    };
    let answer = machine.paused(|host| host.input(&input));
    // Отказ и пустой ответ для кода неразличимы, как и в Office.
    Ok(Value::text(answer.unwrap_or_default()))
}

fn call_by_name(machine: &mut Machine<'_>, own: &[Value]) -> Result<Value, Break> {
    let [Value::Object(object), name, kind, rest @ ..] = own else {
        return Err(Fault::OBJECT.into());
    };
    let name = name.to_text(machine.locale)?.to_lowercase().into();
    let mut passed: Vec<Passed> = rest.iter().cloned().map(Passed::value).collect();
    let kind = kind.whole()?;
    // 4 — Property Let, 8 — Property Set.
    if kind & 12 == 0 {
        return machine.member(object, &name, passed);
    }
    let value = passed.pop().ok_or(Fault::OPTIONAL)?.into_value();
    machine.set_member(object, &name, passed, value, kind & 8 != 0)?;
    Ok(Value::Empty)
}

/// `Partition(25, 0, 100, 10)` — « 20: 29».
fn partition(rules: Rules, own: &[Value]) -> Result<Value, Fault> {
    let own = Arguments::new(rules, own);
    let number = |at| own.long(at).map(i64::from);
    let (value, start, stop, step) = (number(0)?, number(1)?, number(2)?, number(3)?);
    if start < 0 || stop <= start || step < 1 {
        return Err(Fault::ARGUMENT);
    }
    let width = (stop + 1)
        .to_string()
        .len()
        .max((start - 1).to_string().len());
    let (first, last) = if value < start {
        (String::new(), (start - 1).to_string())
    } else if value > stop {
        ((stop + 1).to_string(), String::new())
    } else {
        let first = start + (value - start) / step * step;
        (first.to_string(), (first + step - 1).min(stop).to_string())
    };
    Ok(Value::text(format!("{first:>width$}:{last:>width$}")))
}
