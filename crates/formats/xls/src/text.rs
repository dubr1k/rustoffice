//! Строки книги. Знаки занимают по одному или по два байта, ширину называет
//! признак перед текстом.

use ro_codecs::bytes::Bytes;

use crate::record::Record;

/// Строка с двухбайтовой длиной.
pub fn long(input: &mut Bytes) -> Option<String> {
    let count = usize::from(input.u16()?);
    plain(input, count)
}

/// Строка с однобайтовой длиной.
pub fn short(input: &mut Bytes) -> Option<String> {
    let count = usize::from(input.u8()?);
    plain(input, count)
}

/// Строка, длина которой записана отдельно.
pub fn plain(input: &mut Bytes, count: usize) -> Option<String> {
    let is_wide = input.u8()? & 1 != 0;
    units(input, count, is_wide)
}

fn units(input: &mut Bytes, count: usize, is_wide: bool) -> Option<String> {
    if is_wide {
        return input.utf16(count);
    }
    let data = input.take(count)?;
    Some(data.iter().copied().map(char::from).collect())
}

/// Строка общей таблицы и места, где меняется её шрифт.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Rich {
    /// Единицы UTF-16: места смены шрифта отсчитаны в них.
    pub units: Vec<u16>,
    /// Номер знака и номер шрифта.
    pub runs: Vec<(usize, u16)>,
}

impl Rich {
    pub fn text(&self) -> String {
        String::from_utf16_lossy(&self.units)
    }
}

/// Чтение записи, в которой строки переходят из продолжения в продолжение.
pub struct Spread<'a> {
    data: &'a [u8],
    breaks: &'a [usize],
    at: usize,
}

impl<'a> Spread<'a> {
    pub fn new(record: &'a Record, at: usize) -> Self {
        Self {
            data: &record.data,
            breaks: &record.breaks,
            at,
        }
    }

    fn take(&mut self, count: usize) -> Option<&'a [u8]> {
        let end = self.at.checked_add(count)?;
        let data = self.data.get(self.at..end)?;
        self.at = end;
        Some(data)
    }

    fn u16(&mut self) -> Option<u16> {
        Bytes::new(self.take(2)?).u16()
    }

    /// Знаки. На стыке продолжений ширина записана заново.
    pub fn units(&mut self, count: usize, mut is_wide: bool) -> Option<Vec<u16>> {
        let mut output = Vec::with_capacity(count.min(self.data.len()));
        while output.len() < count {
            if self.breaks.binary_search(&self.at).is_ok() {
                is_wide = self.take(1)?[0] & 1 != 0;
            }
            let next = self.breaks.partition_point(|place| *place <= self.at);
            let end = self.breaks.get(next).copied().unwrap_or(self.data.len());
            let size = if is_wide { 2 } else { 1 };
            let room = end.saturating_sub(self.at) / size;
            if room == 0 {
                return None;
            }
            let part = self.take(room.min(count - output.len()) * size)?;
            if is_wide {
                let (words, _) = part.as_chunks::<2>();
                output.extend(words.iter().map(|word| u16::from_le_bytes(*word)));
            } else {
                output.extend(part.iter().copied().map(u16::from));
            }
        }
        Some(output)
    }

    /// Строка общей таблицы.
    pub fn rich(&mut self) -> Option<Rich> {
        let count = usize::from(self.u16()?);
        let flags = self.take(1)?[0];
        let runs = if flags & 8 != 0 { self.u16()? } else { 0 };
        let extra = if flags & 4 != 0 {
            Bytes::new(self.take(4)?).u32()?
        } else {
            0
        };
        let units = self.units(count, flags & 1 != 0)?;
        let runs = (0..runs)
            .map(|_| Some((usize::from(self.u16()?), self.u16()?)))
            .collect::<Option<Vec<_>>>()?;
        // Чтение иероглифов программа не показывает.
        self.take(extra as usize)?;
        Some(Rich { units, runs })
    }
}

#[cfg(test)]
mod tests {
    use std::borrow::Cow;

    use super::Spread;
    use crate::record::Record;

    #[test]
    fn a_string_changes_its_width_at_a_break() {
        let data = b"\x04\0\0ab\x01\x16\x04\x17\x04";
        let record = Record {
            id: 0xFC,
            data: Cow::Borrowed(data),
            breaks: vec![5],
        };
        let text = Spread::new(&record, 0).rich().map(|rich| rich.text());
        assert_eq!(text.as_deref(), Some("abЖЗ"));
    }
}
