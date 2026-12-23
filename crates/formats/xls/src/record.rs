//! Поток записей. Запись не длиннее 8224 байт, остаток лежит в следующих за
//! ней записях-продолжениях.

use std::borrow::Cow;

use ro_codecs::bytes::Bytes;

use crate::ids;

#[derive(Debug, Clone)]
pub struct Record<'a> {
    pub id: u16,
    pub data: Cow<'a, [u8]>,
    /// Где в данных начинается каждое продолжение: строка на стыке заново
    /// называет ширину своих знаков.
    pub breaks: Vec<usize>,
}

impl Record<'_> {
    pub fn input(&self) -> Bytes<'_> {
        Bytes::new(&self.data)
    }
}

#[derive(Debug, Clone)]
pub struct Records<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Records<'a> {
    /// Записи с этого места потока.
    pub fn new(data: &'a [u8], at: usize) -> Self {
        Self { data, at }
    }

    fn one(&mut self) -> Option<(u16, &'a [u8])> {
        let mut input = Bytes::new(self.data.get(self.at..)?);
        let id = input.u16()?;
        let size = usize::from(input.u16()?);
        // Обрезанный файл отдаёт то, что в нём осталось.
        let data = input.take(size.min(input.len()))?;
        self.at += 4 + data.len();
        Some((id, data))
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let (id, data) = self.one()?;
        let mut record = Record {
            id,
            data: Cow::Borrowed(data),
            breaks: Vec::new(),
        };
        loop {
            let place = self.at;
            match self.one() {
                // Большой список картинок продолжают записи того же вида.
                Some((next, data))
                    if next == ids::CONTINUE
                        || next == ids::DRAWING_GROUP && id == ids::DRAWING_GROUP =>
                {
                    record.breaks.push(record.data.len());
                    record.data.to_mut().extend_from_slice(data);
                }
                _ => {
                    self.at = place;
                    return Some(record);
                }
            }
        }
    }
}
