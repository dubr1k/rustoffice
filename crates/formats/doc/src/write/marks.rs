//! Закладки и участки примечаний: где начались и где кончились.

use std::collections::{HashMap, HashSet};

use ro_codecs::bytes::Put;

use super::names::{head, strings};
use super::plc;

/// Больше закладок Word не допускает.
const MAX_MARKS: usize = 0x3FFB;
const MAX_NAME: usize = 40;

/// Примечание: его номер и участок текста. Знак стоит в конце участка.
#[derive(Debug, Clone, Copy)]
pub struct Remark {
    pub index: usize,
    pub start: u32,
    pub end: u32,
}

#[derive(Debug, Default)]
pub struct Marks {
    open: HashMap<String, u32>,
    bookmarks: Vec<(String, (u32, u32))>,
    known: HashSet<String>,
    open_comments: HashMap<usize, u32>,
    pub comments: Vec<Remark>,
    closed: HashSet<usize>,
}

/// Имя закладки в пределах, которые допускает Word.
fn short(name: &str) -> String {
    let mut count = 0;
    let fits = |symbol: &char| {
        count += symbol.len_utf16();
        count <= MAX_NAME
    };
    let symbols = name.chars().filter(|symbol| !symbol.is_control());
    symbols.take_while(fits).collect()
}

impl Marks {
    pub fn start(&mut self, name: &str, at: u32) {
        self.open.entry(short(name)).or_insert(at);
    }

    pub fn end(&mut self, name: &str, at: u32) {
        let name = short(name);
        let Some(start) = self.open.remove(&name) else {
            return;
        };
        let is_new = self.known.insert(name.to_lowercase());
        if is_new && !name.is_empty() && self.bookmarks.len() < MAX_MARKS {
            self.bookmarks.push((name, (start, at)));
        }
    }

    pub fn open_comment(&mut self, index: usize, at: u32) {
        self.open_comments.entry(index).or_insert(at);
    }

    /// `false` — у этого примечания знак уже стоит.
    pub fn close_comment(&mut self, index: usize, at: u32) -> bool {
        if !self.closed.insert(index) || self.comments.len() >= MAX_MARKS {
            return false;
        }
        let start = self.open_comments.remove(&index).unwrap_or(at);
        self.comments.push(Remark {
            index,
            start,
            end: at,
        });
        true
    }

    /// Имена, начала и концы закладок. `end` — длина всего текста.
    pub fn bookmarks(&mut self, end: u32) -> Option<[Vec<u8>; 3]> {
        if self.bookmarks.is_empty() {
            return None;
        }
        self.bookmarks.sort_by_key(|(_, (start, _))| *start);
        let names: Vec<&String> = self.bookmarks.iter().map(|(name, _)| name).collect();
        let spans: Vec<(u32, u32)> = self.bookmarks.iter().map(|(_, span)| *span).collect();
        let [starts, ends] = ranges(&spans, end + 1);
        Some([strings(&names), starts, ends])
    }

    /// Метки, начала и концы участков с примечаниями. Пустых участков среди
    /// них нет: такое примечание привязано к одному знаку.
    pub fn remarks(&self, end: u32) -> Option<[Vec<u8>; 3]> {
        let mut own: Vec<&Remark> = self.comments.iter().collect();
        own.retain(|own| own.start < own.end);
        if own.is_empty() {
            return None;
        }
        own.sort_by_key(|own| own.start);
        let mut tags = Vec::new();
        head(&mut tags, own.len() as u16, 10);
        for own in &own {
            tags.put_u16(0);
            tags.put_u16(0x0100);
            tags.put_u32(own.index as u32);
            tags.put_u32(u32::MAX);
        }
        let spans: Vec<(u32, u32)> = own.iter().map(|own| (own.start, own.end)).collect();
        let [starts, ends] = ranges(&spans, end + 1);
        Some([tags, starts, ends])
    }
}

/// Начала по порядку и концы по порядку. Начало называет номер своего конца.
fn ranges(spans: &[(u32, u32)], last: u32) -> [Vec<u8>; 2] {
    let mut order: Vec<usize> = (0..spans.len()).collect();
    order.sort_by_key(|index| spans[*index].1);
    let mut numbers = vec![0_u16; spans.len()];
    for (number, index) in order.iter().enumerate() {
        numbers[*index] = number as u16;
    }
    let mut starts = plc(spans.iter().map(|(start, _)| *start).chain([last]));
    for number in numbers {
        starts.put_u16(number);
        starts.put_u16(0);
    }
    let ends = plc(order.iter().map(|index| spans[*index].1).chain([last]));
    [starts, ends]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_nested_bookmark_finds_its_own_end() {
        let [starts, ends] = ranges(&[(0, 9), (2, 5)], 10);
        // Второй участок кончается раньше первого.
        assert_eq!(starts[12..], [1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(ends[..8], [5, 0, 0, 0, 9, 0, 0, 0]);
    }
}
