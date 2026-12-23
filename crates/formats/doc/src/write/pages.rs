//! Страницы оформления: какие правки действуют на байты потока.

use ro_codecs::bytes::Put;

use super::text::Span;

const PAGE: usize = 512;
/// Последний байт страницы — число участков.
const COUNT: usize = PAGE - 1;

/// Чем отличаются страницы символов и абзацев: размер ссылки на правки и
/// наибольшее число участков.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Characters,
    Paragraphs,
}

impl Kind {
    fn step(self) -> usize {
        match self {
            Self::Characters => 1,
            Self::Paragraphs => 13,
        }
    }

    fn limit(self) -> usize {
        match self {
            Self::Characters => 0x65,
            Self::Paragraphs => 0x1D,
        }
    }

    /// Правки вместе с длиной.
    fn record(self, data: &[u8]) -> Vec<u8> {
        let mut output = match self {
            Self::Characters => vec![data.len() as u8],
            // Длина считается словами вместе с собственным байтом.
            Self::Paragraphs if data.len() % 2 == 1 => vec![data.len().div_ceil(2) as u8],
            Self::Paragraphs => vec![0, (data.len() / 2) as u8],
        };
        output.put(data);
        output
    }
}

struct Page {
    kind: Kind,
    start: u32,
    ends: Vec<u32>,
    offsets: Vec<u8>,
    known: Vec<(Vec<u8>, u8)>,
    body: [u8; PAGE],
    /// Где начинаются записанные правки: они растут от конца страницы.
    free: usize,
}

impl Page {
    fn new(kind: Kind, start: u32) -> Self {
        Self {
            kind,
            start,
            ends: Vec::new(),
            offsets: Vec::new(),
            known: Vec::new(),
            body: [0; PAGE],
            free: COUNT,
        }
    }

    /// Добавляет участок. `false` — на странице нет места.
    fn add(&mut self, end: u32, data: &[u8]) -> bool {
        let count = self.ends.len() + 1;
        let front = (count + 1) * 4 + count * self.kind.step();
        if count > self.kind.limit() || front > self.free {
            return false;
        }
        let known = self.known.iter().find(|(own, _)| own == data);
        let offset = match known {
            _ if data.is_empty() => 0,
            Some((_, offset)) => *offset,
            None => {
                let record = self.kind.record(data);
                let Some(start) = self.free.checked_sub(record.len()) else {
                    return false;
                };
                // Ссылка считает по два байта.
                let start = start & !1;
                if start < front {
                    return false;
                }
                self.body[start..start + record.len()].copy_from_slice(&record);
                self.free = start;
                let offset = (start / 2) as u8;
                self.known.push((data.to_vec(), offset));
                offset
            }
        };
        self.ends.push(end);
        self.offsets.push(offset);
        true
    }

    fn put(mut self, stream: &mut Vec<u8>) {
        let mut front = Vec::new();
        front.put_u32(self.start);
        self.ends.iter().for_each(|end| front.put_u32(*end));
        for offset in &self.offsets {
            front.put_u8(*offset);
            front.put(&vec![0; self.kind.step() - 1]);
        }
        self.body[..front.len()].copy_from_slice(&front);
        self.body[COUNT] = self.ends.len() as u8;
        stream.put(&self.body);
    }
}

/// Дополняет поток до границы страницы.
pub fn align(stream: &mut Vec<u8>) {
    stream.resize(stream.len().next_multiple_of(PAGE), 0);
}

/// Записывает участки страницами в конец потока и возвращает их перечень.
/// `base` — где в потоке начинается текст.
pub fn write(kind: Kind, spans: &[Span], base: u32, stream: &mut Vec<u8>) -> Vec<u8> {
    align(stream);
    let first = stream.len() / PAGE;
    let mut starts = Vec::new();
    let mut page = Page::new(kind, base);
    let mut last = base;
    for (end, data) in spans {
        let end = base + end * 2;
        if !page.add(end, data) {
            let full = std::mem::replace(&mut page, Page::new(kind, last));
            starts.push(full.start);
            full.put(stream);
            // На пустой странице место есть всегда: длинные правки вынесены.
            page.add(end, data);
        }
        last = end;
    }
    starts.push(page.start);
    page.put(stream);
    let mut output = Vec::new();
    starts.iter().for_each(|start| output.put_u32(*start));
    output.put_u32(last);
    for index in 0..starts.len() {
        output.put_u32((first + index) as u32);
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bins::Bins;

    #[test]
    fn many_spans_are_split_into_pages_and_found_again() {
        let spans: Vec<Span> = (1..=200_u32)
            .map(|end| (end, vec![0; 2 + end as usize % 7]))
            .collect();
        let mut stream = vec![0; 700];
        let list = write(Kind::Paragraphs, &spans, 0, &mut stream);
        let bins = Bins::read(&list, &stream, true);
        for (index, (_, data)) in spans.iter().enumerate() {
            let own = bins.find(index as u32 * 2).unwrap();
            assert_eq!(own.data, data.as_slice());
        }
        assert!(bins.find(400).is_none());
    }
}
