//! Оформление абзацев и место абзаца в таблице.

use ro_codecs::bytes::Bytes;
use ro_manuscript::{Align, Leading, Line, ParagraphLook, Tab, TabAlign};

use super::look;
use crate::prl::Prls;

/// Промежуток, который Word выбирает сам, как в веб-странице.
const AUTO_SPACE: i32 = 280;
/// Табуляции ближе этого считаются одной.
const CLOSE: i32 = 25;

#[derive(Debug, Clone, Default)]
pub(super) struct State {
    pub style: u16,
    pub look: ParagraphLook,
    /// Номер списка в файле с единицы, ноль — без списка.
    pub list: Option<u16>,
    pub level: Option<u8>,
    is_table: bool,
    depth: i32,
    /// Конец строки таблицы, а не абзац.
    pub is_row_end: bool,
    /// Конец ячейки и строки во вложенной таблице.
    pub is_inner_cell: bool,
    pub is_inner_row: bool,
}

impl State {
    /// Уровень вложенности таблиц, ноль — вне таблицы.
    pub fn depth(&self) -> usize {
        match (self.is_table, usize::try_from(self.depth).unwrap_or(0)) {
            (false, _) => 0,
            (true, depth) => depth.max(1),
        }
    }

    pub fn styled(style: u16) -> Self {
        Self {
            style,
            ..Self::default()
        }
    }

    /// `stream` — поток данных, где лежат длинные перечни правок.
    pub fn apply(&mut self, data: &[u8], stream: &[u8]) {
        for (id, value) in Prls::new(data) {
            let far = distant(id, &value, stream);
            for (id, value) in Prls::new(far) {
                let _ = self.one(id, value);
            }
            let _ = self.one(id, value);
        }
    }

    fn one(&mut self, id: u16, mut value: Bytes) -> Option<()> {
        let look = &mut self.look;
        match id {
            0x4600 => self.style = value.u16()?,
            0x2403 | 0x2461 => {
                look.align = Some(match value.u8()? {
                    0 => Align::Start,
                    1 => Align::Center,
                    2 => Align::End,
                    _ => Align::Justify,
                });
            }
            0x2405 => look.keep_lines = Some(value.u8()? != 0),
            0x2406 => look.keep_next = Some(value.u8()? != 0),
            0x2407 => look.page_break = Some(value.u8()? != 0),
            0x2431 => look.widow_control = Some(value.u8()? != 0),
            0x246D => look.contextual = Some(value.u8()? != 0),
            0x260A => self.level = Some(value.u8()?.min(8)),
            0x460B => {
                self.list = Some(match value.u16()? {
                    own @ 1..=0x07FE => own,
                    _ => 0,
                });
            }
            0x840E | 0x845D => look.end = Some(i32::from(value.i16()?)),
            0x840F | 0x845E => look.start = Some(i32::from(value.i16()?)),
            0x8411 | 0x8460 => look.first = Some(i32::from(value.i16()?)),
            0x4610 | 0x465F => {
                let more = i32::from(value.i16()?);
                look.start = Some((look.start.unwrap_or(0) + more).max(0));
            }
            0x6412 => {
                let (size, is_multiple) = (i32::from(value.i16()?), value.i16()? != 0);
                look.leading = Some(match size {
                    0 => Leading::Lines(240),
                    _ if is_multiple => Leading::Lines(size.abs()),
                    1.. => Leading::AtLeast(size),
                    _ => Leading::Exactly(-size),
                });
            }
            0xA413 => look.before = Some(i32::from(value.u16()?)),
            0xA414 => look.after = Some(i32::from(value.u16()?)),
            0x245B if value.u8()? != 0 => look.before = Some(AUTO_SPACE),
            0x245C if value.u8()? != 0 => look.after = Some(AUTO_SPACE),
            0xC60D => tabs(value, false, &mut look.tabs)?,
            0xC615 => tabs(value, true, &mut look.tabs)?,
            0x2640 => look.outline = Some(value.u8()?.min(9)),
            0x6424 => look.edges[0] = look::old_edge(&mut value)?,
            0x6425 => look.edges[3] = look::old_edge(&mut value)?,
            0x6426 => look.edges[2] = look::old_edge(&mut value)?,
            0x6427 => look.edges[1] = look::old_edge(&mut value)?,
            0xC64E => look.edges[0] = look::edge(&mut value)?,
            0xC64F => look.edges[3] = look::edge(&mut value)?,
            0xC650 => look.edges[2] = look::edge(&mut value)?,
            0xC651 => look.edges[1] = look::edge(&mut value)?,
            0x442D => look.fill = look::old_shade(&mut value)?,
            0xC64D => look.fill = look::shade(&mut value)?,
            0x2416 => self.is_table = value.u8()? != 0,
            0x2417 => self.is_row_end = value.u8()? != 0,
            0x6649 => self.depth = value.i32()?,
            0x664A => self.depth = self.depth.saturating_add(value.i32()?),
            0x244B => self.is_inner_cell = value.u8()? != 0,
            0x244C => self.is_inner_row = value.u8()? != 0,
            _ => {}
        }
        Some(())
    }
}

/// Правки, которые вынесены в поток данных.
pub(super) fn distant<'a>(id: u16, value: &Bytes, stream: &'a [u8]) -> &'a [u8] {
    let read = || {
        let place = value.clone().u32()? as usize;
        let mut input = Bytes::new(stream.get(place..)?);
        let size = usize::from(input.u16()?);
        input.take(size)
    };
    match id {
        0x6645 | 0x6646 | 0x646B => read().unwrap_or_default(),
        _ => &[],
    }
}

fn tabs(mut value: Bytes, has_ranges: bool, known: &mut Vec<Tab>) -> Option<()> {
    let count = usize::from(value.u8()?);
    let mut places = Vec::new();
    for _ in 0..count {
        places.push((i32::from(value.i16()?), CLOSE));
    }
    if has_ranges {
        for place in &mut places {
            place.1 = i32::from(value.i16()?).max(CLOSE);
        }
    }
    known.retain(|tab| {
        let is_far = |(place, range): &(i32, i32)| (tab.place - place).abs() > *range;
        places.iter().all(is_far)
    });
    let count = usize::from(value.u8()?);
    let mut places = Vec::new();
    for _ in 0..count {
        places.push(i32::from(value.i16()?));
    }
    for place in places {
        let raw = value.u8()?;
        let align = match raw & 7 {
            0 | 6 => TabAlign::Start,
            1 => TabAlign::Center,
            2 => TabAlign::End,
            3 => TabAlign::Decimal,
            // Вертикальная черта табуляцией не является.
            _ => continue,
        };
        let leader = match raw >> 3 & 7 {
            1 | 5 => Line::Dots,
            2 => Line::Dashes,
            3 | 4 => Line::Solid,
            _ => Line::None,
        };
        known.retain(|tab| tab.place != place);
        known.push(Tab {
            place,
            align,
            leader,
        });
    }
    known.sort_by_key(|tab| tab.place);
    Some(())
}
