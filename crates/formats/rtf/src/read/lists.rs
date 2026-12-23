//! Списки: описания, их замены и записи старого вида.

use std::collections::HashMap;

use ro_manuscript::{Level, List, Marker, TextLook};

use super::Reader;
use super::state::{Closing, Dest, State};

/// Одна запись таблицы замен.
#[derive(Debug, Clone, Default)]
struct Override {
    list: i32,
    number: i32,
    /// Уровень, который сейчас описывается, и новые начала.
    level: Option<usize>,
    starts: Vec<(usize, u32)>,
}

#[derive(Default)]
pub(super) struct Lists {
    known: HashMap<i32, List>,
    list: List,
    id: i32,
    level: Level,
    change: Option<Override>,
    changes: Vec<Override>,
    /// Место списка с номером `\ls` в документе.
    places: HashMap<i32, usize>,
    ready: Vec<List>,
    simple: [Option<usize>; 2],
}

impl Lists {
    pub fn open(&mut self) {
        self.list = List::default();
        self.id = 0;
    }

    pub fn close(&mut self) {
        let list = std::mem::take(&mut self.list);
        self.known.insert(self.id, list);
    }

    pub fn open_level(&mut self) {
        self.level = Level {
            start: 1,
            ..Level::default()
        };
    }

    pub fn close_level(&mut self, state: &State, is_symbol: bool) {
        let mut level = std::mem::take(&mut self.level);
        if is_symbol {
            // Знаки символьных шрифтов лежат в отдельной области Юникода.
            let move_symbol = |symbol: char| match u32::from(symbol) {
                code @ 32..256 => char::from_u32(0xF000 + code).unwrap_or(symbol),
                _ => symbol,
            };
            level.text = level.text.chars().map(move_symbol).collect();
        }
        level.start_indent = state.look.start.unwrap_or_default();
        level.first_indent = state.look.first.unwrap_or_default();
        level.look = TextLook {
            style: None,
            ..state.text.clone()
        };
        // Внутри замены уровень описан заново, его берёт исходный список.
        if self.change.is_none() && self.list.levels.len() < usize::from(List::LEVELS) {
            self.list.levels.push(level);
        }
    }

    /// Первый знак — длина, номера уровней записаны знаками с кодом меньше 9.
    pub fn level_text(&mut self, text: &str) {
        let mut symbols = text.chars();
        let len = symbols.next().map_or(0, |first| first as usize);
        self.level.text.clear();
        for symbol in symbols.take(len) {
            match u32::from(symbol) {
                level @ 0..=8 => self.level.text += &format!("%{}", level + 1),
                _ => self.level.text.push(symbol),
            }
        }
    }

    pub fn open_override(&mut self) {
        self.change = Some(Override::default());
    }

    pub fn close_override(&mut self) {
        self.changes.extend(self.change.take());
    }

    /// Место списка в документе. Каждая замена — самостоятельная нумерация.
    pub fn place(&mut self, number: i32) -> Option<usize> {
        if let Some(place) = self.places.get(&number) {
            return Some(*place);
        }
        let mut changes = self.changes.iter();
        let change = changes.find(|change| change.number == number)?;
        let mut list = self.known.get(&change.list)?.clone();
        for (level, start) in &change.starts {
            if let Some(level) = list.levels.get_mut(*level) {
                level.start = *start;
            }
        }
        self.ready.push(list);
        self.places.insert(number, self.ready.len() - 1);
        Some(self.ready.len() - 1)
    }

    /// Обычный список для записи `\pn`.
    pub fn simple(&mut self, is_numbered: bool) -> usize {
        let place = &mut self.simple[usize::from(is_numbered)];
        *place.get_or_insert_with(|| {
            self.ready.push(List::simple(is_numbered));
            self.ready.len() - 1
        })
    }

    pub fn finish(&mut self) -> Vec<List> {
        std::mem::take(&mut self.ready)
    }
}

impl Reader {
    pub(super) fn list_word(&mut self, word: &str, value: Option<i32>) -> bool {
        let number = value.unwrap_or_default();
        match word {
            "listid" => match &mut self.lists.change {
                Some(change) => change.list = number,
                None => self.lists.id = number,
            },
            "levelnfc" | "levelnfcn" => self.lists.level.marker = Marker::of_number(number),
            "levelstartat" => {
                let start = number.clamp(0, 32_767) as u32;
                match &mut self.lists.change {
                    Some(change) => {
                        let level = change.level.unwrap_or_default();
                        change.starts.push((level, start));
                    }
                    None => self.lists.level.start = start,
                }
            }
            "lfolevel" => {
                if let Some(change) = &mut self.lists.change {
                    change.level = Some(change.level.map_or(0, |level| level + 1));
                }
            }
            "ls" => match &mut self.lists.change {
                Some(change) => change.number = number,
                None if self.state.is_sheet => self.sheet.list = value,
                None => {
                    let level = self.state.look.list.map_or(0, |(_, level)| level);
                    let place = self.lists.place(number);
                    self.state.look.list = place.map(|place| (place, level));
                }
            },
            "ilvl" => {
                let level = number.clamp(0, 8) as u8;
                let place = self.state.look.list.map_or(usize::MAX, |(place, _)| place);
                self.state.look.list = Some((place, level));
            }
            "pnlvlbody" | "pndec" | "pnucltr" | "pnlcltr" | "pnucrm" | "pnlcrm"
                if self.state.dest == Dest::Quiet =>
            {
                self.closing(Closing::Bullet(true));
            }
            _ => return false,
        }
        true
    }
}
