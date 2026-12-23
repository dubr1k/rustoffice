//! Поток записей. Длинная запись продолжается следующими.

use ro_codecs::bytes::Put;

use crate::ids;

/// Наибольшая длина данных одной записи.
pub const LIMIT: usize = 8224;

#[derive(Debug, Default)]
pub struct Stream {
    pub bytes: Vec<u8>,
}

impl Stream {
    fn one(&mut self, id: u16, data: &[u8]) {
        self.bytes.put_u16(id);
        self.bytes.put_u16(data.len() as u16);
        self.bytes.put(data);
    }

    pub fn put(&mut self, id: u16, data: &[u8]) {
        let (first, rest) = data.split_at(data.len().min(LIMIT));
        self.one(id, first);
        for part in rest.chunks(LIMIT) {
            self.one(ids::CONTINUE, part);
        }
    }

    /// Запись, части которой уже разделены: стыки строк описаны внутри.
    pub fn parts(&mut self, id: u16, parts: &[Vec<u8>]) {
        for (index, part) in parts.iter().enumerate() {
            self.one(if index == 0 { id } else { ids::CONTINUE }, part);
        }
    }

    pub fn word(&mut self, id: u16, value: u16) {
        self.put(id, &value.to_le_bytes());
    }
}

/// Данные, которые переходят из записи в её продолжения.
#[derive(Debug)]
pub struct Spread {
    pub parts: Vec<Vec<u8>>,
}

impl Spread {
    pub fn new(start: Vec<u8>) -> Self {
        Self { parts: vec![start] }
    }

    fn last(&mut self) -> &mut Vec<u8> {
        if self.parts.is_empty() {
            self.parts.push(Vec::new());
        }
        let last = self.parts.len() - 1;
        &mut self.parts[last]
    }

    fn room(&mut self) -> usize {
        LIMIT - self.last().len().min(LIMIT)
    }

    /// Номер части и место в ней.
    pub fn place(&self) -> (usize, usize) {
        let last = self.parts.len().saturating_sub(1);
        (last, self.parts.last().map_or(0, Vec::len))
    }

    /// Данные, которые разделять нельзя.
    pub fn whole(&mut self, data: &[u8]) {
        if self.room() < data.len() {
            self.parts.push(Vec::new());
        }
        self.last().put(data);
    }

    /// Знаки строки. На стыке их ширина записывается заново.
    pub fn units(&mut self, units: &[u16], is_wide: bool) {
        let size = if is_wide { 2 } else { 1 };
        let mut rest = units;
        while !rest.is_empty() {
            if self.room() < size {
                self.parts.push(vec![u8::from(is_wide)]);
            }
            let count = (self.room() / size).min(rest.len());
            let (part, next) = rest.split_at(count);
            let output = self.last();
            for unit in part {
                if is_wide {
                    output.put_u16(*unit);
                } else {
                    output.put_u8(*unit as u8);
                }
            }
            rest = next;
        }
    }
}
