//! Общая таблица строк.

use std::collections::HashMap;

use ro_codecs::bytes::Put;

use super::stream::{Spread, Stream};
use super::text;
use crate::ids;

/// Наибольшая длина текста ячейки.
const MAX_LENGTH: usize = 32_767;

type Item = (Vec<u16>, Vec<(u16, u16)>);

#[derive(Debug, Default)]
pub struct Strings {
    list: Vec<Item>,
    known: HashMap<Item, u32>,
    /// Сколько ячеек пользуется таблицей.
    uses: u32,
}

impl Strings {
    /// Номер строки. `runs` — номер знака и шрифт с него.
    pub fn index(&mut self, text: &str, runs: Vec<(u16, u16)>) -> u32 {
        self.uses += 1;
        let item = (text::units(text, MAX_LENGTH), runs);
        if let Some(index) = self.known.get(&item) {
            return *index;
        }
        let index = self.list.len() as u32;
        self.known.insert(item.clone(), index);
        self.list.push(item);
        index
    }

    /// Таблица и указатель на каждую её группу строк.
    pub fn put(&self, output: &mut Stream) {
        let mut head = Vec::new();
        head.put_u32(self.uses);
        head.put_u32(self.list.len() as u32);
        let mut spread = Spread::new(head);
        let group = (self.list.len() / 128 + 1).max(8);
        let mut places = Vec::new();
        for (index, (units, runs)) in self.list.iter().enumerate() {
            let is_wide = text::is_wide(units);
            let mut head = Vec::new();
            head.put_u16(units.len() as u16);
            head.put_u8(u8::from(is_wide) | u8::from(!runs.is_empty()) << 3);
            if !runs.is_empty() {
                head.put_u16(runs.len() as u16);
            }
            spread.whole(&head);
            if index % group == 0 {
                let (part, at) = spread.place();
                places.push((part, at - head.len()));
            }
            spread.units(units, is_wide);
            for (at, font) in runs {
                let mut run = Vec::new();
                run.put_u16(*at);
                run.put_u16(*font);
                spread.whole(&run);
            }
        }
        // Части идут подряд, у каждой четыре байта заголовка.
        let mut starts = vec![output.bytes.len()];
        for part in &spread.parts {
            let last = starts.last().copied().unwrap_or(0);
            starts.push(last + part.len() + 4);
        }
        output.parts(ids::SST, &spread.parts);
        let mut index = Vec::new();
        index.put_u16(group as u16);
        for (part, at) in places {
            index.put_u32((starts[part] + 4 + at) as u32);
            index.put_u16((at + 4) as u16);
            index.put_u16(0);
        }
        output.put(ids::STRING_INDEX, &index);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::record::Records;
    use crate::text::Spread as Reader;

    #[test]
    fn long_strings_continue_in_the_next_records() {
        let long: String = std::iter::repeat_n('Ж', 9000).collect();
        let mut strings = Strings::default();
        assert_eq!(strings.index("plain", Vec::new()), 0);
        assert_eq!(strings.index(&long, vec![(2, 5)]), 1);
        assert_eq!(strings.index("plain", Vec::new()), 0);
        let mut stream = Stream::default();
        strings.put(&mut stream);
        let record = Records::new(&stream.bytes, 0).next().unwrap();
        let mut reader = Reader::new(&record, 8);
        assert_eq!(reader.rich().unwrap().text(), "plain");
        let rich = reader.rich().unwrap();
        assert_eq!((rich.text(), rich.runs), (long, vec![(2, 5)]));
    }
}
