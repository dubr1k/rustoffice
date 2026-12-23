//! Поток записей BIFF12: номер, длина и данные.

use ro_calc::{Cell, MAX_COLUMNS, MAX_ROWS, Range};
use ro_codecs::CodecError;
use ro_codecs::bytes::{Bytes, Put};

/// Версия программы, с которой появились записи внутри блока.
pub const EXCEL_2010: [u8; 4] = [0x02, 0x0E, 0, 0];

#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    pub id: u16,
    pub data: Bytes<'a>,
}

/// Записи части. Целость потока проверяется до обхода, поэтому дальше
/// оборваться он не может.
#[derive(Clone)]
pub struct Records<'a> {
    input: Bytes<'a>,
}

impl<'a> Records<'a> {
    pub fn open(part: &str, data: &'a [u8]) -> Result<Self, CodecError> {
        let records = Self {
            input: Bytes::new(data),
        };
        let mut probe = records.clone();
        while probe.next().is_some() {}
        if probe.input.is_empty() {
            Ok(records)
        } else {
            Err(CodecError::malformed(part, "truncated BIFF12 record"))
        }
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Record<'a>> {
        let mut input = self.input;
        let low = input.u8()?;
        let id = if low & 0x80 == 0 {
            u16::from(low)
        } else {
            u16::from(low & 0x7F) | u16::from(input.u8()? & 0x7F) << 7
        };
        let mut size = 0;
        for shift in [0, 7, 14, 21] {
            let part = input.u8()?;
            size |= usize::from(part & 0x7F) << shift;
            if part & 0x80 == 0 {
                break;
            }
        }
        let data = Bytes::new(input.take(size)?);
        self.input = input;
        Some(Record { id, data })
    }
}

/// Дописывает запись.
pub fn put(output: &mut Vec<u8>, id: u16, data: &[u8]) {
    if id < 0x80 {
        output.push(id as u8);
    } else {
        output.push(id as u8 | 0x80);
        output.push((id >> 7) as u8);
    }
    let mut size = data.len();
    loop {
        let part = (size & 0x7F) as u8;
        size >>= 7;
        if size == 0 {
            output.push(part);
            break;
        }
        output.push(part | 0x80);
    }
    output.extend_from_slice(data);
}

/// Чтение и запись составных полей BIFF12.
pub trait Fields {
    /// Текст с длиной в четыре байта.
    fn string(&mut self) -> Option<String>;
    /// То же, но текста может не быть вовсе.
    #[allow(clippy::option_option)]
    fn maybe_string(&mut self) -> Option<Option<String>>;
    fn range(&mut self) -> Option<Range>;
    /// Несколько областей через пробел, как в атрибуте `sqref`.
    fn ranges(&mut self) -> Option<Vec<Range>>;
}

impl Fields for Bytes<'_> {
    fn string(&mut self) -> Option<String> {
        self.maybe_string().map(Option::unwrap_or_default)
    }

    fn maybe_string(&mut self) -> Option<Option<String>> {
        let count = self.u32()?;
        if count == u32::MAX {
            return Some(None);
        }
        self.utf16(count as usize).map(Some)
    }

    fn range(&mut self) -> Option<Range> {
        let [top, bottom, left, right] = [self.u32()?, self.u32()?, self.u32()?, self.u32()?];
        let fits = top <= bottom && bottom < MAX_ROWS && left <= right && right < MAX_COLUMNS;
        fits.then(|| Range::new(Cell::new(top, left), Cell::new(bottom, right)))
    }

    fn ranges(&mut self) -> Option<Vec<Range>> {
        let count = self.i32()?;
        (0..count.max(0)).map(|_| self.range()).collect()
    }
}

pub trait PutFields: Put {
    fn put_string(&mut self, text: &str) {
        self.put_u32(text.encode_utf16().count() as u32);
        self.put_utf16(text);
    }

    fn put_maybe(&mut self, text: Option<&str>) {
        match text {
            Some(text) => self.put_string(text),
            None => self.put_u32(u32::MAX),
        }
    }

    fn put_range(&mut self, range: Range) {
        self.put_u32(range.start.row);
        self.put_u32(range.end.row);
        self.put_u32(range.start.column);
        self.put_u32(range.end.column);
    }

    fn put_ranges(&mut self, ranges: &[Range]) {
        self.put_u32(ranges.len() as u32);
        for range in ranges {
            self.put_range(*range);
        }
    }
}

impl<T: Put> PutFields for T {}

/// Собирает число из признаков: первый попадает в младший бит.
pub fn bits(flags: &[bool]) -> u32 {
    let flags = flags.iter().rev();
    flags.fold(0, |sum, flag| sum << 1 | u32::from(*flag))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_and_sizes_take_as_many_bytes_as_needed() {
        let mut data = Vec::new();
        put(&mut data, 7, &[1, 2]);
        put(&mut data, 637, &[0; 200]);
        // Пример из описания формата: запись 637 длиной 200 байтов.
        assert_eq!(data[4..8], [0b1111_1101, 0b100, 0b1100_1000, 1]);
        let sizes: Vec<_> = Records::open("part", &data)
            .unwrap()
            .map(|record| (record.id, record.data.len()))
            .collect();
        assert_eq!(sizes, [(7, 2), (637, 200)]);
        assert!(Records::open("part", &data[..20]).is_err());
    }

    #[test]
    fn flags_start_from_the_low_bit() {
        assert_eq!(bits(&[true, false, true]), 0b101);
    }
}
