//! Данные столбца: сегменты с повторами и упаковкой в биты.

use std::sync::Arc;

use crate::Fault;
use crate::dictionary::Entries;

/// Номер пустого значения и первый номер словаря.
const BLANK: u32 = 2;
const FIRST: u32 = 3;
/// Запись о повторе с этим числом означает «следующие значения упакованы».
const PACKED: u32 = u32::MAX;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Text,
    Whole,
    Real,
    Date,
    Logical,
    Currency,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Value {
    Blank,
    Text(Arc<str>),
    Number(f64),
    Logical(bool),
    /// Дни от 30 декабря 1899 года.
    Date(f64),
}

/// Как восстановить значение по номеру.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Encoding {
    Dictionary(String),
    /// `(номер + base) / magnitude`.
    Formula {
        base: f64,
        magnitude: f64,
    },
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(crate) struct Segment {
    pub rows: usize,
    pub packed: usize,
    pub width: u32,
    /// Номера идут подряд и не хранятся: так сжат столбец с номером строки.
    pub is_serial: bool,
    /// Номер, от которого отсчитаны упакованные значения.
    pub least: u32,
    pub has_blanks: bool,
}

const WRONG: Fault = Fault::Broken("column data");

fn long(data: &mut &[u8]) -> Result<usize, Fault> {
    let (own, rest) = data.split_first_chunk::<8>().ok_or(WRONG)?;
    *data = rest;
    usize::try_from(u64::from_le_bytes(*own)).map_err(|_| WRONG)
}

fn take<'d>(data: &mut &'d [u8]) -> Result<&'d [[u8; 8]], Fault> {
    let count = long(data)?;
    let size = count.checked_mul(8).ok_or(WRONG)?;
    let (own, rest) = data.split_at_checked(size).ok_or(WRONG)?;
    *data = rest;
    Ok(own.as_chunks::<8>().0)
}

/// Номера значений всех строк столбца.
pub(crate) fn ids(mut data: &[u8], segments: &[Segment]) -> Result<Vec<u32>, Fault> {
    let mut output = Vec::new();
    for own in segments {
        let runs = take(&mut data)?;
        let words = take(&mut data)?;
        let end = output.len() + own.rows;
        if own.packed > 0 && !own.is_serial && !(1..=32).contains(&own.width) {
            return Err(Fault::Unsupported("column compression"));
        }
        let per_word = 64 / own.width.max(1) as usize;
        let mask = (1u64 << own.width) - 1;
        // Единственное нулевое слово означает, что все значения наименьшие.
        let is_even = words.len() == 1 && words[0] == [0; 8];
        let unpack = |at: usize| {
            if at >= own.packed {
                return Err(WRONG);
            }
            if own.is_serial {
                let at = u32::try_from(at).map_err(|_| WRONG)?;
                return at.checked_add(own.least).ok_or(WRONG);
            }
            if is_even {
                return Ok(own.least);
            }
            let word = words.get(at / per_word).ok_or(WRONG)?;
            let shift = (at % per_word) as u32 * own.width;
            let part = (u64::from_le_bytes(*word) >> shift & mask) as u32;
            part.checked_add(own.least).ok_or(WRONG)
        };
        let mut used = 0;
        for [a, b, c, d, repeat @ ..] in runs {
            // В хвосте списка повторов бывает мусор, поэтому конец задаёт
            // число строк.
            let left = end - output.len();
            if left == 0 {
                break;
            }
            let value = u32::from_le_bytes([*a, *b, *c, *d]);
            let count = (u32::from_le_bytes(*repeat) as usize).min(left);
            if value as usize + used == PACKED as usize {
                for at in used..used + count {
                    output.push(unpack(at)?);
                }
                used += count;
            } else {
                output.resize(output.len() + count, value);
            }
        }
        if output.len() != end {
            return Err(WRONG);
        }
    }
    Ok(output)
}

/// Превращает номера в значения.
pub(crate) fn values(
    ids: &[u32],
    segments: &[Segment],
    encoding: &Encoding,
    entries: Option<&Entries>,
    kind: Kind,
) -> Result<Vec<Value>, Fault> {
    let real = |number: f64| match kind {
        Kind::Date => Value::Date(number),
        Kind::Logical => Value::Logical(number != 0.0),
        Kind::Currency => Value::Number(number / 10_000.0),
        _ => Value::Number(number),
    };
    let mut output = Vec::with_capacity(ids.len());
    let mut rest = ids;
    for own in segments {
        let (part, tail) = rest.split_at_checked(own.rows).ok_or(WRONG)?;
        rest = tail;
        match (encoding, entries) {
            (Encoding::Dictionary(_), Some(entries)) => {
                for id in part {
                    if *id <= BLANK {
                        output.push(Value::Blank);
                        continue;
                    }
                    let at = (id - FIRST) as usize;
                    let value = match entries {
                        Entries::Whole(own) => own.get(at).map(|own| real(*own as f64)),
                        Entries::Real(own) => own.get(at).map(|own| real(*own)),
                        Entries::Text(own) => own.get(at).map(|own| Value::Text(own.clone())),
                    };
                    output.push(value.ok_or(WRONG)?);
                }
            }
            (Encoding::Formula { base, magnitude }, _) => {
                for id in part {
                    output.push(if own.has_blanks && *id == BLANK {
                        Value::Blank
                    } else {
                        real((f64::from(*id) + base) / magnitude)
                    });
                }
            }
            _ => return Err(WRONG),
        }
    }
    Ok(output)
}
