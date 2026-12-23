//! Списки. Номера Word хранит у списка, поэтому каждый новый ряд
//! нумерованных абзацев — отдельный список.

use std::collections::HashMap;
use std::rc::Rc;

use ro_manuscript::{Level, List, Marker, TextLook};

use super::looks::twips;
use crate::file::File;
use crate::text::{self, Digits, Label};

#[derive(Default)]
pub struct Lists {
    levels: HashMap<u64, Rc<[text::Level]>>,
    /// Списки со знаками общие для всего документа.
    plain: HashMap<u64, usize>,
    /// Стиль и список, который продолжается сейчас.
    current: Option<(u64, usize)>,
    pub list: Vec<List>,
}

fn level(all: &[text::Level], place: usize) -> Level {
    let own = &all[place];
    let (marker, text) = match &own.label {
        Label::None => (Marker::None, String::new()),
        Label::Text(own) => (Marker::Bullet, own.clone()),
        Label::Number(digits, before, after) => {
            let marker = match digits {
                Digits::Decimal => Marker::Decimal,
                Digits::UpperRoman => Marker::UpperRoman,
                Digits::LowerRoman => Marker::LowerRoman,
                Digits::UpperLetter => Marker::UpperLetter,
                Digits::LowerLetter => Marker::LowerLetter,
            };
            let first = if own.is_tiered { 0 } else { place };
            let numbers = (first..=place).map(|own| format!("%{}", own + 1));
            let numbers: Vec<String> = numbers.collect();
            (marker, format!("{before}{}{after}", numbers.join(".")))
        }
    };
    Level {
        marker,
        text,
        start: 1,
        start_indent: twips(own.indent + own.text_indent),
        first_indent: -twips(own.text_indent),
        look: TextLook::default(),
    }
}

impl Lists {
    /// Список и уровень абзаца. `None` — абзац без отметки.
    pub fn place(&mut self, file: &File, own: Option<(u64, usize)>) -> Option<(usize, u8)> {
        let Some((id, place)) = own else {
            self.current = None;
            return None;
        };
        let read = || text::levels(file, id).into();
        let levels = Rc::clone(self.levels.entry(id).or_insert_with(read));
        // Абзац без отметки внутри списка его не прерывает.
        if levels.get(place)?.label == Label::None {
            return None;
        }
        let known = self.current.filter(|(own, _)| *own == id);
        let known = known.map(|(_, index)| index);
        let index = known.or_else(|| self.plain.get(&id).copied());
        let index = index.unwrap_or_else(|| {
            let levels: Vec<Level> = (0..levels.len()).map(|own| level(&levels, own)).collect();
            let is_plain = levels.iter().all(|own| own.marker == Marker::Bullet);
            self.list.push(List { levels });
            let index = self.list.len() - 1;
            if is_plain {
                self.plain.insert(id, index);
            }
            index
        });
        self.current = Some((id, index));
        Some((index, place as u8))
    }

    /// Новый поток текста начинает нумерацию заново.
    pub fn restart(&mut self) {
        self.current = None;
    }
}
