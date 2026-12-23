//! Записи рисунка: заголовок с видом и длиной, внутри — данные или другие
//! записи.

use ro_codecs::bytes::Bytes;

#[derive(Debug, Clone, Copy)]
pub struct Record<'a> {
    /// Версия: у контейнеров она равна 15.
    pub version: u8,
    /// Дополнительный признак: вид фигуры или число свойств.
    pub instance: u16,
    pub kind: u16,
    pub data: &'a [u8],
    /// Место данных от начала разбираемого куска.
    pub at: usize,
}

impl<'a> Record<'a> {
    pub fn is_container(&self) -> bool {
        self.version == 15
    }

    pub fn children(&self) -> Records<'a> {
        Records::new(self.data)
    }

    pub fn input(&self) -> Bytes<'a> {
        Bytes::new(self.data)
    }

    /// Первая вложенная запись этого вида.
    pub fn child(&self, kind: u16) -> Option<Record<'a>> {
        self.children().find(|record| record.kind == kind)
    }
}

/// Записи одного уровня. Обрезанная запись отдаётся до конца данных: рисунок
/// часто повреждён только в хвосте.
#[derive(Debug, Clone)]
pub struct Records<'a> {
    data: &'a [u8],
    at: usize,
}

impl<'a> Records<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self { data, at: 0 }
    }

    /// Сколько байтов уже разобрано.
    pub fn position(&self) -> usize {
        self.at
    }
}

impl<'a> Iterator for Records<'a> {
    type Item = Record<'a>;

    fn next(&mut self) -> Option<Self::Item> {
        let mut input = Bytes::new(self.data.get(self.at..)?);
        let head = input.u16()?;
        let kind = input.u16()?;
        let size = input.u32()? as usize;
        let start = self.at + 8;
        let end = start.saturating_add(size).min(self.data.len());
        self.at = end;
        Some(Record {
            version: (head & 15) as u8,
            instance: head >> 4,
            kind,
            data: &self.data[start..end],
            at: start,
        })
    }
}
