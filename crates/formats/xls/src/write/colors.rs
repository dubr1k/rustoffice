//! Палитра новой книги. Цвета, которых в ней нет, занимают свободные места.

use ro_codecs::bytes::Put;

use super::stream::Stream;
use crate::{ids, palette};

/// Номер первого изменяемого цвета.
const FIRST: u16 = 8;

pub struct Colors {
    slots: [[u8; 3]; 56],
    is_used: [bool; 56],
}

impl Default for Colors {
    fn default() -> Self {
        Self {
            slots: palette::usual(),
            is_used: [false; 56],
        }
    }
}

fn distance(own: [u8; 3], other: [u8; 3]) -> u32 {
    let sides = own.iter().zip(&other);
    sides
        .map(|(own, other)| u32::from(own.abs_diff(*other)).pow(2))
        .sum()
}

impl Colors {
    /// Номер цвета: точный, пока в палитре есть место, затем ближайший.
    pub fn index(&mut self, color: [u8; 3]) -> u16 {
        let known = self.slots.iter().position(|own| *own == color);
        let place = known.or_else(|| {
            let free = self.is_used.iter().rposition(|used| !used)?;
            self.slots[free] = color;
            Some(free)
        });
        let place = place.unwrap_or_else(|| {
            let all = self.slots.iter().enumerate();
            let nearest = all.min_by_key(|(_, own)| distance(**own, color));
            nearest.map_or(0, |(index, _)| index)
        });
        self.is_used[place] = true;
        place as u16 + FIRST
    }

    pub fn is_exact(&self, index: u16, color: [u8; 3]) -> bool {
        self.slots.get(usize::from(index - FIRST)) == Some(&color)
    }

    pub fn put(&self, output: &mut Stream) {
        if self.slots == palette::usual() {
            return;
        }
        let mut data = Vec::new();
        data.put_u16(self.slots.len() as u16);
        for [red, green, blue] in self.slots {
            data.put(&[red, green, blue, 0]);
        }
        output.put(ids::PALETTE, &data);
    }
}

/// Точный цвет в расширении оформления: вид, оттенок, значение и запас.
pub fn full([red, green, blue]: [u8; 3], output: &mut Vec<u8>) {
    output.put_u16(2);
    output.put_u16(0);
    output.put(&[red, green, blue, 0xFF]);
    output.put(&[0; 8]);
}

/// Точный цвет условного формата и вкладки листа.
pub fn precise([red, green, blue]: [u8; 3], output: &mut Vec<u8>) {
    output.put_u32(2);
    output.put(&[red, green, blue, 0xFF]);
    output.put_f64(0.0);
}

/// Цвет диаграммы и примечания.
pub fn plain([red, green, blue]: [u8; 3], output: &mut Vec<u8>) {
    output.put(&[red, green, blue, 0]);
}
