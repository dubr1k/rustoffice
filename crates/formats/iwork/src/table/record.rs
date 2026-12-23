//! Запись ячеек. Номера стилей, форматов и примечаний остаются прежними,
//! меняется только значение.

use std::collections::BTreeMap;

use super::{DAY, START};
use crate::file::{Draft, Message};

/// Новое значение ячейки. Текст уже лежит в общем списке таблицы.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Fresh {
    Blank,
    Number(f64),
    Bool(bool),
    Text(u32),
    Error,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Change {
    pub value: Fresh,
    /// Формула та же, изменился только её результат.
    pub keeps_formula: bool,
}

/// Строка таблицы с новыми ячейками.
pub struct Row {
    pub message: Vec<u8>,
    /// Столбцы, в которых записей раньше не было.
    pub added: Vec<u32>,
    /// Номера текстов, которые больше не нужны своим ячейкам.
    pub freed: Vec<u32>,
}

/// Начало записи: версия, вид значения, запас и признаки полей.
const HEAD: usize = 12;
const VERSION: u8 = 5;
/// Байты вместо записей для программ до 2019 года.
const OLD: &[u8] = "🤠".as_bytes();
/// Признаки полей.
const TEXT: u32 = 3;
const RICH: u32 = 4;
const FORMULA: u32 = 9;
const ERROR: u32 = 11;

/// Вид значения, запас и поля: признак и байты каждого.
type Fields<'a> = (u8, [u8; 6], Vec<(u32, &'a [u8])>);

fn fields(data: &[u8]) -> Option<Fields<'_>> {
    let (head, mut rest) = data.split_first_chunk::<HEAD>()?;
    let [VERSION, kind, spare @ .., a, b, c, d] = *head else {
        return None;
    };
    let flags = u32::from_le_bytes([a, b, c, d]);
    // Поля неизвестной длины сдвинули бы все остальные.
    if flags >> 21 != 0 {
        return None;
    }
    let mut output = Vec::new();
    for bit in (0..=20).filter(|bit| flags >> bit & 1 != 0) {
        let size = match bit {
            0 => 16,
            1 | 2 => 8,
            _ => 4,
        };
        let (own, tail) = rest.split_at_checked(size)?;
        output.push((bit, own));
        rest = tail;
    }
    Some((kind, spare, output))
}

/// Десятичное число IEEE 754-2008 на 128 битов из самой короткой записи.
fn decimal(value: f64) -> [u8; 16] {
    const BIAS: i32 = 0x1820;
    let text = format!("{:e}", value.abs());
    let (digits, exponent) = text.split_once('e').unwrap_or((&text, "0"));
    let (whole, part) = digits.split_once('.').unwrap_or((digits, ""));
    let mantissa: u128 = format!("{whole}{part}").parse().unwrap_or(0);
    let exponent = exponent.parse::<i32>().unwrap_or(0) - part.len() as i32;
    let sign = u128::from(value < 0.0) << 127;
    (sign | ((exponent + BIAS) as u128) << 113 | mantissa).to_le_bytes()
}

/// Запись ячейки с новым значением. `None` — прежняя запись не понята.
fn record(old: Option<&[u8]>, change: Change) -> Option<(Vec<u8>, Option<u32>)> {
    let (kind, spare, old) = match old {
        Some(own) => fields(own)?,
        None => (0, [0; 6], Vec::new()),
    };
    let mut parts: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    let mut freed = None;
    for (bit, own) in old {
        let is_value = matches!(bit, 0..=RICH | ERROR);
        if bit == TEXT {
            freed = own.first_chunk().map(|own| u32::from_le_bytes(*own));
        }
        if !is_value && (bit != FORMULA || change.keeps_formula) {
            parts.insert(bit, own.to_vec());
        }
    }
    let long = |own: f64| own.to_le_bytes().to_vec();
    let (kind, value) = match change.value {
        Fresh::Blank => (0, None),
        // Дата, длительность и деньги остаются собой.
        Fresh::Number(own) => match kind {
            5 => (5, Some((2, long((own - START) * DAY)))),
            7 => (7, Some((1, long(own * DAY)))),
            10 => (10, Some((0, decimal(own).to_vec()))),
            _ => (2, Some((0, decimal(own).to_vec()))),
        },
        Fresh::Bool(own) => (6, Some((1, long(f64::from(u8::from(own)))))),
        Fresh::Text(key) => (3, Some((TEXT, key.to_le_bytes().to_vec()))),
        Fresh::Error => (8, None),
    };
    parts.extend(value);
    let flags = parts.keys().fold(0_u32, |sum, bit| sum | 1 << bit);
    let mut output = vec![VERSION, kind];
    output.extend(spare);
    output.extend(flags.to_le_bytes());
    output.extend(parts.into_values().flatten());
    Some((output, freed))
}

/// Новая строка: `own` — прежняя, если она была. `None` — строка записана
/// старой программой или повреждена.
pub fn row(own: Option<Message>, index: u64, changes: &BTreeMap<u32, Change>) -> Option<Row> {
    let own = own.unwrap_or_default();
    let is_wide = own.flag(8).unwrap_or(false);
    let scale = if is_wide { 4 } else { 1 };
    let (data, offsets) = match (own.bytes(6), own.bytes(7)) {
        (Some(data), Some(offsets)) => (data, offsets),
        // У пустой строки записей нет ни в каком виде.
        _ if own.number(2).unwrap_or(0) == 0 => (&[][..], &[][..]),
        _ => return None,
    };
    let (offsets, _) = offsets.as_chunks::<2>();
    let mut starts: Vec<(usize, u32)> = (0..)
        .zip(offsets)
        .filter_map(|(column, own)| {
            let own = usize::try_from(i16::from_le_bytes(*own)).ok()?;
            Some((own * scale, column))
        })
        .collect();
    starts.sort_unstable();
    let mut cells: BTreeMap<u32, Vec<u8>> = BTreeMap::new();
    for (place, (start, column)) in starts.iter().enumerate() {
        let end = starts.get(place + 1).map_or(data.len(), |own| own.0);
        cells.insert(*column, data.get(*start..end)?.to_vec());
    }
    let (mut added, mut freed) = (Vec::new(), Vec::new());
    for (column, change) in changes {
        let old = cells.get(column).map(Vec::as_slice);
        if old.is_none() {
            added.push(*column);
        }
        let (fresh, key) = record(old, *change)?;
        freed.extend(key);
        cells.insert(*column, fresh);
    }
    let count = cells
        .keys()
        .next_back()
        .map_or(0, |last| *last as usize + 1);
    let mut places = vec![-1_i16; offsets.len().max(count)];
    let mut storage = Vec::new();
    let number = cells.len() as u64;
    for (column, mut own) in cells {
        // Места записаны в четвёрках байтов.
        own.resize(own.len().next_multiple_of(4), 0);
        places[column as usize] = i16::try_from(storage.len() / 4).ok()?;
        storage.extend(own);
    }
    let places: Vec<u8> = places.into_iter().flat_map(i16::to_le_bytes).collect();
    let mut output = Draft::default();
    output.number(1, own.number(1).unwrap_or(index));
    output.number(2, number);
    output.bytes(3, OLD);
    output.bytes(4, OLD);
    output.number(5, u64::from(VERSION));
    output.bytes(6, &storage);
    output.bytes(7, &places);
    output.number(8, 1);
    for (field, raw, _) in own.fields()? {
        if field > 8 {
            output.raw(raw);
        }
    }
    Some(Row {
        message: output.finish(),
        added,
        freed,
    })
}

#[cfg(test)]
mod tests {
    use super::super::cells::{self, Content};
    use super::*;

    fn change(value: Fresh, keeps_formula: bool) -> Change {
        Change {
            value,
            keeps_formula,
        }
    }

    #[test]
    fn cells_are_read_back() {
        let changes = BTreeMap::from([
            (0, change(Fresh::Number(-1234.56), false)),
            (2, change(Fresh::Text(9), false)),
            (3, change(Fresh::Bool(true), false)),
        ]);
        let own = row(None, 4, &changes).unwrap();
        assert_eq!(own.added, [0, 2, 3]);
        let first = own.message;
        let read = cells::row(Message::new(&first));
        let values: Vec<_> = read.iter().map(|own| (own.0, own.1.content)).collect();
        let expected = [
            (0, Content::Number(-1234.56)),
            (2, Content::Text(9)),
            (3, Content::Bool(true)),
        ];
        assert_eq!(values, expected);
        // Остальные ячейки строки не меняются.
        let changes = BTreeMap::from([(2, change(Fresh::Number(1e300), false))]);
        let own = row(Some(Message::new(&first)), 4, &changes).unwrap();
        assert_eq!((own.freed, own.added.len()), (vec![9], 0));
        let read = cells::row(Message::new(&own.message));
        assert_eq!(read[0].1.content, Content::Number(-1234.56));
        assert_eq!(read[1].1.content, Content::Number(1e300));
    }

    #[test]
    fn styles_and_dates_survive_a_new_value() {
        // Дата с формулой 4 и стилем 7.
        let mut old = vec![VERSION, 5, 0, 0, 0, 0, 0, 0];
        old.extend((1_u32 << 2 | 1 << 5 | 1 << 9).to_le_bytes());
        old.extend(0_f64.to_le_bytes());
        old.extend([7, 0, 0, 0, 4, 0, 0, 0]);
        let fresh = |keeps: bool| {
            let change = change(Fresh::Number(START + 1.0), keeps);
            let (own, _) = record(Some(&old), change).unwrap();
            let (kind, _, parts) = fields(&own).unwrap();
            assert_eq!((kind, parts[0]), (5, (2, &DAY.to_le_bytes()[..])));
            parts.iter().map(|own| own.0).collect::<Vec<u32>>()
        };
        assert_eq!(fresh(true), [2, 5, 9]);
        assert_eq!(fresh(false), [2, 5]);
    }
}
