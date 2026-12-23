//! Страницы оформления: какие правки действуют на байты потока.

use ro_codecs::bytes::Bytes;

use crate::plc::Plc;

const PAGE: usize = 512;

/// Участок потока с одним оформлением.
#[derive(Debug, Clone, Copy)]
pub struct Span<'a> {
    pub start: u32,
    pub end: u32,
    /// У абзаца первыми двумя байтами стоит номер стиля.
    pub data: &'a [u8],
}

/// Участки по порядку мест.
#[derive(Debug, Default)]
pub struct Bins<'a>(Vec<Span<'a>>);

impl<'a> Bins<'a> {
    pub fn read(list: &[u8], stream: &'a [u8], is_paragraphs: bool) -> Self {
        let mut spans = Vec::new();
        let mut known = std::collections::HashSet::new();
        for (_, mut input) in Plc::new(list, 4).iter() {
            let Some(number) = input.u32().map(|number| number & 0x3F_FFFF) else {
                break;
            };
            // Повтор страницы бывает только в повреждённом файле.
            if !known.insert(number) {
                continue;
            }
            let start = number as usize * PAGE;
            if let Some(page) = stream.get(start..start + PAGE) {
                read_page(page, is_paragraphs, &mut spans);
            }
        }
        spans.sort_by_key(|span| span.start);
        Self(spans)
    }

    pub fn find(&self, place: u32) -> Option<&Span<'a>> {
        let next = self.0.partition_point(|span| span.start <= place);
        let span = self.0.get(next.checked_sub(1)?)?;
        (place < span.end).then_some(span)
    }

    /// Где после этого места оформление может измениться.
    pub fn next(&self, place: u32) -> u32 {
        if let Some(span) = self.find(place) {
            return span.end;
        }
        let next = self.0.partition_point(|span| span.start <= place);
        self.0.get(next).map_or(u32::MAX, |span| span.start)
    }
}

fn read_page<'a>(page: &'a [u8], is_paragraphs: bool, spans: &mut Vec<Span<'a>>) {
    let count = usize::from(page[PAGE - 1]);
    let step = if is_paragraphs { 13 } else { 1 };
    let mut places = Bytes::new(page);
    let places: Vec<u32> = (0..=count).map_while(|_| places.u32()).collect();
    for index in 0..count {
        let (Some(start), Some(end)) = (places.get(index), places.get(index + 1)) else {
            break;
        };
        let Some(offset) = page.get((count + 1) * 4 + index * step) else {
            break;
        };
        let data = match usize::from(*offset) * 2 {
            0 => Some(&[][..]),
            offset if is_paragraphs => paragraph(&page[offset..]),
            offset => character(&page[offset..]),
        };
        if start < end {
            spans.push(Span {
                start: *start,
                end: *end,
                data: data.unwrap_or_default(),
            });
        }
    }
}

fn paragraph(data: &[u8]) -> Option<&[u8]> {
    let mut input = Bytes::new(data);
    let size = match input.u8()? {
        0 => usize::from(input.u8()?) * 2,
        words => usize::from(words) * 2 - 1,
    };
    input.take(size)
}

fn character(data: &[u8]) -> Option<&[u8]> {
    let mut input = Bytes::new(data);
    let size = usize::from(input.u8()?);
    input.take(size)
}
