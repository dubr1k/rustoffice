//! `BinaryFormat.*`: описание двоичного файла по частям.
//!
//! Формат — функция от двоичных данных. Вложенный формат продолжает чтение с
//! места, где остановился внешний: вместо данных он получает `null`, а место
//! хранит вычислитель.

use std::sync::Arc;

use super::{Arguments, Row, arity, values_of, wrong_type};
use crate::eval::Eval;
use crate::fault::Fault;
use crate::value::{Cell, Function, Record, Value};

/// Место в данных, которые сейчас разбирает формат.
#[derive(Clone)]
pub(crate) struct Reader {
    bytes: Arc<[u8]>,
    at: usize,
    end: usize,
    is_little: bool,
}

macro_rules! number {
    ($name:literal, $kind:ident, $size:literal) => {
        ($name, 1, 1, |e, a| {
            read(e, a.at(0), &|e| {
                let (own, is_little) = take::<$size>(e)?;
                let number = match is_little {
                    true => $kind::from_le_bytes(own),
                    false => $kind::from_be_bytes(own),
                };
                Ok(Value::Number(number as f64))
            })
        })
    };
}

pub(super) const TABLE: &[Row] = &[
    ("BinaryFormat.7BitEncodedSignedInteger", 1, 1, |e, a| {
        read(e, a.at(0), &|e| {
            Ok(Value::Number(packed(e)?.cast_signed() as f64))
        })
    }),
    ("BinaryFormat.7BitEncodedUnsignedInteger", 1, 1, |e, a| {
        read(e, a.at(0), &|e| Ok(Value::Number(packed(e)? as f64)))
    }),
    ("BinaryFormat.Binary", 0, 1, |_, a| {
        let length = a.at(0).clone();
        Ok(format(move |e| {
            let count = length_of(e, &length)?;
            Ok(Value::Binary(slice(e, count)?.into()))
        }))
    }),
    number!("BinaryFormat.Byte", u8, 1),
    ("BinaryFormat.ByteOrder", 2, 2, |_, a| {
        let (inner, is_little) = (a.function(0)?.clone(), a.number(1)? == 0.0);
        Ok(format(move |e| {
            let before = std::mem::replace(&mut reader(e)?.is_little, is_little);
            let value = e.call(&inner, &[Value::Null]);
            reader(e)?.is_little = before;
            value
        }))
    }),
    ("BinaryFormat.Choice", 2, 4, |_, a| {
        let (first, choose) = (a.function(0)?.clone(), a.function(1)?.clone());
        let combine = a.at(3).clone();
        Ok(format(move |e| {
            let key = e.call(&first, &[Value::Null])?;
            let chosen = e.call(&choose, std::slice::from_ref(&key))?;
            let value = part(e, &chosen)?;
            match combine.is_null() {
                true => Ok(value),
                false => e.call(&combine, &[key, value]),
            }
        }))
    }),
    ("BinaryFormat.Decimal", 1, 1, |e, a| {
        read(e, a.at(0), &|e| {
            // Три части числа и слово со знаком и степенью десяти.
            let (own, is_little) = take::<16>(e)?;
            let mut words = [0_u32; 4];
            for (word, bytes) in words.iter_mut().zip(own.as_chunks::<4>().0) {
                *word = match is_little {
                    true => u32::from_le_bytes(*bytes),
                    false => u32::from_be_bytes(*bytes),
                };
            }
            let [low, middle, high, flags] = words;
            let scale = flags >> 16 & 0xFF;
            if scale > 28 || flags & 0x7F00_FFFF != 0 {
                return Err(wrong());
            }
            let whole = u128::from(high) << 64 | u128::from(middle) << 32 | u128::from(low);
            let sign = if flags >> 31 == 1 { "-" } else { "" };
            let text = format!("{sign}{whole}e-{scale}");
            text.parse().map(Value::Number).map_err(|_| wrong())
        })
    }),
    number!("BinaryFormat.Double", f64, 8),
    ("BinaryFormat.Group", 2, 4, |_, a| {
        let first = a.function(0)?.clone();
        let group = values_of(a.list(1)?)?;
        let members: Result<Vec<Member>, Fault> = group.iter().map(Member::read).collect();
        let (members, extra, last) = (members?, a.at(2).clone(), a.at(3).clone());
        Ok(format(move |e| grouped(e, &first, &members, &extra, &last)))
    }),
    ("BinaryFormat.Length", 2, 2, |_, a| {
        let (inner, length) = (a.function(0)?.clone(), a.at(1).clone());
        Ok(format(move |e| {
            let count = length_of(e, &length)?;
            let own = reader(e)?;
            let (end, before) = (own.at + count, own.end);
            if end > before {
                return Err(short());
            }
            own.end = end;
            let value = e.call(&inner, &[Value::Null]);
            let own = reader(e)?;
            // Непрочитанный остаток пропускается.
            (own.at, own.end) = (end, before);
            value
        }))
    }),
    ("BinaryFormat.List", 1, 2, |_, a| {
        let (inner, count) = (a.function(0)?.clone(), a.at(1).clone());
        Ok(format(move |e| {
            let mut items = Vec::new();
            let wanted = match &count {
                Value::Number(_) => Some(std::slice::from_ref(&count).count(0)?),
                own if is_format(own) => Some(length_of(e, own)?),
                _ => None,
            };
            loop {
                let is_done = match wanted {
                    Some(wanted) => items.len() >= wanted,
                    None => reader(e)?.at >= reader(e)?.end,
                };
                if is_done {
                    break;
                }
                e.spend(1)?;
                let before = reader(e)?.at;
                let value = e.call(&inner, &[Value::Null])?;
                let is_last = match (&count, wanted) {
                    (Value::Function(_), None) => {
                        let more = e.call(&count, std::slice::from_ref(&value))?;
                        !crate::eval::logical(&more)?
                    }
                    // Формат без байтов не дошёл бы до конца никогда.
                    (_, None) => reader(e)?.at == before,
                    _ => false,
                };
                items.push(value);
                if is_last {
                    break;
                }
            }
            Ok(Value::list(items))
        }))
    }),
    ("BinaryFormat.Null", 1, 1, |e, a| {
        read(e, a.at(0), &|_| Ok(Value::Null))
    }),
    ("BinaryFormat.Record", 1, 1, |_, a| {
        let own = a.record(0)?.clone();
        Ok(format(move |e| {
            let mut fields = Vec::with_capacity(own.cells.len());
            for (name, cell) in own.fields() {
                fields.push((name.clone(), Ok(part(e, &cell.clone()?)?)));
            }
            Ok(Value::Record(Record::new(fields)?))
        }))
    }),
    number!("BinaryFormat.SignedInteger16", i16, 2),
    number!("BinaryFormat.SignedInteger32", i32, 4),
    number!("BinaryFormat.SignedInteger64", i64, 8),
    number!("BinaryFormat.Single", f32, 4),
    ("BinaryFormat.Text", 1, 2, |_, a| {
        let (length, encoding) = (a.at(0).clone(), a.at(1).clone());
        Ok(format(move |e| {
            let count = length_of(e, &length)?;
            let bytes = Value::Binary(slice(e, count)?.into());
            super::data::decoded(&bytes, &encoding).map(Value::text)
        }))
    }),
    ("BinaryFormat.Transform", 2, 2, |_, a| {
        let (inner, change) = (a.function(0)?.clone(), a.function(1)?.clone());
        Ok(format(move |e| {
            let value = e.call(&inner, &[Value::Null])?;
            e.call(&change, &[value])
        }))
    }),
    number!("BinaryFormat.UnsignedInteger16", u16, 2),
    number!("BinaryFormat.UnsignedInteger32", u32, 4),
    number!("BinaryFormat.UnsignedInteger64", u64, 8),
];

/// Читает данные с начала или продолжает чтение внешнего формата.
fn read(eval: &mut Eval<'_>, source: &Value, body: &dyn Fn(&mut Eval<'_>) -> Cell) -> Cell {
    match source {
        Value::Null if eval.reader.is_some() => body(eval),
        Value::Binary(bytes) => {
            let own = Reader {
                bytes: bytes.clone(),
                at: 0,
                end: bytes.len(),
                is_little: false,
            };
            let before = eval.reader.replace(own);
            let value = body(eval);
            eval.reader = before;
            value
        }
        other => Err(wrong_type(other, "binary")),
    }
}

fn format(body: impl Fn(&mut Eval<'_>) -> Cell + Send + Sync + 'static) -> Value {
    Value::Function(Function::Format(Arc::new(move |eval, a| {
        read(eval, a.at(0), &body)
    })))
}

/// Формат отличается от обычной функции: её зовут с готовым значением.
fn is_format(value: &Value) -> bool {
    match value {
        Value::Function(Function::Format(_)) => true,
        Value::Function(Function::Native(own)) => {
            own.name.starts_with("BinaryFormat.") && arity(value) == 1
        }
        _ => false,
    }
}

/// Значение поля: формат читается, остальное берётся как есть.
fn part(eval: &mut Eval<'_>, own: &Value) -> Cell {
    match is_format(own) {
        true => eval.call(own, &[Value::Null]),
        false => Ok(own.clone()),
    }
}

fn reader<'e>(eval: &'e mut Eval<'_>) -> Result<&'e mut Reader, Fault> {
    eval.reader.as_mut().ok_or_else(short)
}

fn slice(eval: &mut Eval<'_>, count: usize) -> Result<Vec<u8>, Fault> {
    let own = reader(eval)?;
    let end = own.at.checked_add(count).filter(|end| *end <= own.end);
    let end = end.ok_or_else(short)?;
    let bytes = own.bytes[own.at..end].to_vec();
    own.at = end;
    Ok(bytes)
}

fn take<const N: usize>(eval: &mut Eval<'_>) -> Result<([u8; N], bool), Fault> {
    let bytes = slice(eval, N)?;
    let own = bytes.try_into().map_err(|_| short())?;
    Ok((own, reader(eval)?.is_little))
}

/// Число по семь бит: старший бит байта говорит, что есть продолжение.
fn packed(eval: &mut Eval<'_>) -> Result<u64, Fault> {
    let mut output = 0_u64;
    for shift in (0..64).step_by(7) {
        let ([byte], _) = take::<1>(eval)?;
        output |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Ok(output);
        }
    }
    Err(wrong())
}

/// Длина: число, формат, который читает её перед данными, или всё до конца.
fn length_of(eval: &mut Eval<'_>, length: &Value) -> Result<usize, Fault> {
    let value = match length {
        Value::Null => {
            let own = reader(eval)?;
            return Ok(own.end - own.at);
        }
        own => part(eval, own)?,
    };
    std::slice::from_ref(&value).count(0)
}

/// Ожидаемый элемент группы: `{ключ, формат, вхождение, умолчание, правка}`.
struct Member {
    key: Value,
    format: Value,
    /// 0 — можно без него, 1 — ровно один, 2 — сколько угодно.
    occurrence: i32,
    default: Value,
    change: Value,
}

impl Member {
    fn read(own: &Value) -> Result<Self, Fault> {
        let Value::List(items) = own else {
            return Err(wrong_type(own, "list"));
        };
        let items = values_of(items)?;
        Ok(Self {
            key: items.at(0).clone(),
            format: items.function(1)?.clone(),
            occurrence: items.number_or(2, 1.0)? as i32,
            default: items.at(3).clone(),
            change: items.at(4).clone(),
        })
    }
}

fn grouped(
    eval: &mut Eval<'_>,
    first: &Value,
    members: &[Member],
    extra: &Value,
    last: &Value,
) -> Cell {
    let mut found: Vec<Vec<Value>> = vec![Vec::new(); members.len()];
    while reader(eval)?.at < reader(eval)?.end {
        eval.spend(1)?;
        let key = eval.call(first, &[Value::Null])?;
        if !last.is_null() && key.equals(last)? {
            break;
        }
        let mut place = None;
        for (at, member) in members.iter().enumerate() {
            if place.is_none() && member.key.equals(&key)? {
                place = Some(at);
            }
        }
        let Some(at) = place else {
            if extra.is_null() {
                return Err(wrong());
            }
            // Данные незнакомого ключа читаются и отбрасываются.
            let own = eval.call(extra, &[key])?;
            part(eval, &own)?;
            continue;
        };
        if members[at].occurrence != 2 && !found[at].is_empty() {
            return Err(wrong());
        }
        found[at].push(part(eval, &members[at].format)?);
    }
    let mut output = Vec::with_capacity(members.len());
    for (member, mut values) in members.iter().zip(found) {
        let value = match (member.occurrence, values.is_empty()) {
            (2, true) if !member.default.is_null() => member.default.clone(),
            (2, _) => Value::list(values),
            (1, true) => return Err(wrong()),
            (_, true) => {
                output.push(member.default.clone());
                continue;
            }
            _ => values.remove(0),
        };
        output.push(match member.change.is_null() {
            true => value,
            false => eval.call(&member.change, &[value])?,
        });
    }
    Ok(Value::list(output))
}

fn short() -> Fault {
    Fault::format(
        "двоичные данные закончились раньше, чем описано",
        "the binary data ended before the format did",
    )
}

fn wrong() -> Fault {
    Fault::format(
        "двоичные данные не подходят к описанию",
        "the binary data doesn't match the format",
    )
}
