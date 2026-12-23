//! Списки: описания уровней и ссылки на них.

use std::collections::HashMap;

use ro_codecs::bytes::Bytes;
use ro_manuscript::{Level, List, Marker, TextLook};

use super::look::{self, Marks};
use super::paragraphs::State;
use super::styles::Sheet;

#[derive(Debug, Clone, Default)]
struct Known {
    list: List,
    /// Стили, связанные с уровнями.
    styles: Vec<u16>,
}

/// Ссылка на список. Своё начало нумерации делает его отдельным.
#[derive(Debug, Clone, Default)]
struct Change {
    list: i32,
    starts: Vec<(usize, u32)>,
    levels: Vec<(usize, Level)>,
}

#[derive(Debug, Default)]
pub(super) struct Lists {
    known: HashMap<i32, Known>,
    changes: Vec<Change>,
    /// Место ссылки и места списков без своих изменений.
    places: HashMap<u16, usize>,
    shared: HashMap<i32, usize>,
    /// Список, который называет стиль списка.
    linked: HashMap<u16, u16>,
    ready: Vec<List>,
}

impl Lists {
    /// `lists` — описания вместе с уровнями за ними, `changes` — ссылки.
    pub fn read(lists: &[u8], changes: &[u8], sheet: &Sheet) -> Self {
        let mut output = Self::default();
        let _ = output.descriptions(Bytes::new(lists), sheet);
        let _ = output.references(Bytes::new(changes), sheet);
        output
    }

    fn descriptions(&mut self, mut input: Bytes, sheet: &Sheet) -> Option<()> {
        let count = input.u16()?;
        let mut heads = Vec::new();
        for _ in 0..count {
            let id = input.i32()?;
            input.skip(4)?;
            let mut styles = Vec::new();
            for _ in 0..List::LEVELS {
                styles.push(input.u16()?);
            }
            let [flags, _] = input.array()?;
            heads.push((id, styles, flags & 1 != 0));
        }
        for (id, styles, is_simple) in heads {
            let count = if is_simple { 1 } else { List::LEVELS };
            let mut list = List::default();
            for _ in 0..count {
                list.levels.push(level(&mut input, sheet)?);
            }
            self.known.insert(id, Known { list, styles });
        }
        Some(())
    }

    fn references(&mut self, mut input: Bytes, sheet: &Sheet) -> Option<()> {
        let count = input.u32()?;
        let mut sizes = Vec::new();
        for _ in 0..count {
            let list = input.i32()?;
            input.skip(8)?;
            let [size, _, _, _] = input.array()?;
            sizes.push(size);
            self.changes.push(Change {
                list,
                ..Change::default()
            });
        }
        for (index, size) in sizes.into_iter().enumerate() {
            input.skip(4)?;
            for _ in 0..size {
                let start = input.i32()?;
                let flags = input.u32()?;
                let place = (flags & 0x0F).min(8) as usize;
                let own = &mut self.changes[index];
                if flags & 0x20 != 0 {
                    own.levels.push((place, level(&mut input, sheet)?));
                } else if flags & 0x10 != 0 {
                    own.starts.push((place, start.clamp(0, 32_767) as u32));
                }
            }
        }
        Some(())
    }

    fn change(&self, number: u16) -> Option<&Change> {
        self.changes.get(usize::from(number).checked_sub(1)?)
    }

    pub fn link(&mut self, style: u16, number: Option<u16>) {
        if let Some(number) = number {
            self.linked.insert(style, number);
        }
    }

    /// Уровень, с которым связан стиль.
    pub fn level_of(&self, number: u16, style: u16) -> Option<u8> {
        let known = self.known.get(&self.change(number)?.list)?;
        let place = known.styles.iter().position(|own| *own == style)?;
        Some(place as u8)
    }

    /// Место списка в общем описании.
    pub fn place(&mut self, number: u16) -> Option<usize> {
        if let Some(place) = self.places.get(&number) {
            return Some(*place);
        }
        let change = self.change(number)?.clone();
        let is_shared = change.starts.is_empty() && change.levels.is_empty();
        let shared = self.shared.get(&change.list).copied();
        let place = match shared.filter(|_| is_shared) {
            Some(place) => place,
            None => {
                let mut list = self.known.get(&change.list)?.list.clone();
                for (index, start) in change.starts {
                    if let Some(level) = list.levels.get_mut(index) {
                        level.start = start;
                    }
                }
                for (index, own) in change.levels {
                    if let Some(level) = list.levels.get_mut(index) {
                        *level = own;
                    }
                }
                self.ready.push(list);
                self.ready.len() - 1
            }
        };
        if is_shared {
            self.shared.insert(change.list, place);
        }
        self.places.insert(number, place);
        Some(place)
    }

    pub fn finish(&mut self) -> Vec<List> {
        std::mem::take(&mut self.ready)
    }
}

fn level(input: &mut Bytes, sheet: &Sheet) -> Option<Level> {
    let start = input.i32()?;
    let [kind, _] = input.array()?;
    input.skip(9 + 1 + 4 + 4)?;
    let [characters, paragraphs, _, _] = input.array()?;
    let mut state = State::default();
    state.apply(input.take(usize::from(paragraphs))?, &[]);
    let mut own = TextLook::default();
    let data = input.take(usize::from(characters))?;
    look::text(data, &mut own, &mut Marks::default(), sheet, &|look| {
        look.clone()
    });
    let count = usize::from(input.u16()?);
    let mut text = String::new();
    let mut units = Vec::new();
    for _ in 0..count {
        match input.u16()? {
            // Номера уровней записаны знаками с кодом меньше девяти.
            place @ 0..=8 => {
                text += &String::from_utf16_lossy(&std::mem::take(&mut units));
                text += &format!("%{}", place + 1);
            }
            unit => units.push(unit),
        }
    }
    text += &String::from_utf16_lossy(&units);
    Some(Level {
        marker: Marker::of_number(i32::from(kind)),
        text,
        start: start.clamp(0, 32_767) as u32,
        start_indent: state.look.start.unwrap_or_default(),
        first_indent: state.look.first.unwrap_or_default(),
        look: TextLook { style: None, ..own },
    })
}
