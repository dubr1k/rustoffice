//! Свойства фигуры: номер и число, у сложных рядом лежат байты.

use std::collections::HashMap;

use ro_codecs::bytes::Bytes;

use crate::Record;

/// Номера свойств, которыми пользуется программа.
pub mod id {
    pub const ROTATION: u16 = 4;
    pub const TEXT: u16 = 128;
    pub const TEXT_LEFT: u16 = 129;
    pub const TEXT_TOP: u16 = 130;
    pub const TEXT_RIGHT: u16 = 131;
    pub const TEXT_BOTTOM: u16 = 132;
    pub const WRAP: u16 = 133;
    pub const ANCHOR: u16 = 135;
    pub const FLOW: u16 = 136;
    pub const TEXT_FLAGS: u16 = 191;
    /// Текст объекта WordArt.
    pub const ART_TEXT: u16 = 192;
    pub const ART_SIZE: u16 = 195;
    pub const ART_FONT: u16 = 197;
    pub const CROP_TOP: u16 = 256;
    pub const CROP_BOTTOM: u16 = 257;
    pub const CROP_LEFT: u16 = 258;
    pub const CROP_RIGHT: u16 = 259;
    pub const PICTURE: u16 = 260;
    pub const PICTURE_NAME: u16 = 261;
    pub const LEFT: u16 = 320;
    pub const TOP: u16 = 321;
    pub const RIGHT: u16 = 322;
    pub const BOTTOM: u16 = 323;
    pub const PATH_KIND: u16 = 324;
    pub const VERTICES: u16 = 325;
    pub const SEGMENTS: u16 = 326;
    pub const ADJUST: u16 = 327;
    pub const FILL_KIND: u16 = 384;
    pub const FILL_COLOR: u16 = 385;
    pub const FILL_OPACITY: u16 = 386;
    pub const FILL_BACK: u16 = 387;
    pub const FILL_BACK_OPACITY: u16 = 388;
    pub const FILL_PICTURE: u16 = 390;
    pub const FILL_ANGLE: u16 = 395;
    pub const FILL_FOCUS: u16 = 396;
    pub const FILL_TO: u16 = 397;
    pub const FILL_STOPS: u16 = 407;
    pub const FILL_FLAGS: u16 = 447;
    pub const LINE_COLOR: u16 = 448;
    pub const LINE_OPACITY: u16 = 449;
    pub const LINE_WIDTH: u16 = 459;
    pub const LINE_DASH: u16 = 462;
    pub const LINE_HEAD: u16 = 464;
    pub const LINE_TAIL: u16 = 465;
    pub const LINE_HEAD_WIDTH: u16 = 466;
    pub const LINE_HEAD_LENGTH: u16 = 467;
    pub const LINE_TAIL_WIDTH: u16 = 468;
    pub const LINE_TAIL_LENGTH: u16 = 469;
    pub const LINE_FLAGS: u16 = 511;
    pub const SHADOW_COLOR: u16 = 513;
    pub const SHADOW_OPACITY: u16 = 516;
    pub const SHADOW_X: u16 = 517;
    pub const SHADOW_Y: u16 = 518;
    pub const SHADOW_FLAGS: u16 = 575;
    pub const MASTER: u16 = 769;
    pub const NAME: u16 = 896;
    pub const DESCRIPTION: u16 = 897;
    pub const WRAP_LEFT: u16 = 900;
    pub const WRAP_TOP: u16 = 901;
    pub const WRAP_RIGHT: u16 = 902;
    pub const WRAP_BOTTOM: u16 = 903;
    pub const PLACE_X: u16 = 911;
    pub const PLACE_X_FROM: u16 = 912;
    pub const PLACE_Y: u16 = 913;
    pub const PLACE_Y_FROM: u16 = 914;
    pub const GROUP_FLAGS: u16 = 959;
}

/// Основная таблица свойств и две дополнительные.
pub(crate) const TABLES: [u16; 3] = [0xF00B, 0xF121, 0xF122];

/// Свойства с массивами: точки соединения, вершины, отрезки, ручки, формулы,
/// места текста, цвета градиента, штрихи, контур обтекания и строки таблицы.
const ARRAYS: [u16; 11] = [325, 326, 337, 338, 341, 342, 343, 407, 463, 899, 928];
/// Число элементов, запас и размер элемента перед массивом.
const ARRAY_HEAD: usize = 6;

/// Размер массива в файле. Часть программ не считает в длине заголовок, и без
/// поправки сбились бы все следующие свойства.
fn array_size(data: &[u8], size: usize) -> usize {
    let word = |at: usize| Some(u16::from_le_bytes([*data.get(at)?, *data.get(at + 1)?]));
    let Some((count, own)) = word(0).zip(word(4)) else {
        return size;
    };
    // Отрицательный размер означает сокращённые элементы.
    let own = match own as i16 {
        own @ ..0 => usize::from(own.unsigned_abs() >> 2),
        own => own as usize,
    };
    match usize::from(count) * own == size && size > 0 {
        true => size + ARRAY_HEAD,
        false => size,
    }
}

#[derive(Debug, Clone, Default)]
pub struct Properties<'a> {
    simple: HashMap<u16, u32>,
    complex: HashMap<u16, &'a [u8]>,
}

impl<'a> Properties<'a> {
    /// Добавляет свойства из таблицы. Поздняя таблица важнее.
    pub fn add(&mut self, record: &Record<'a>) {
        let mut input = record.input();
        let count = usize::from(record.instance);
        let Some(table) = input.take(count * 6) else {
            return;
        };
        let mut table = Bytes::new(table);
        while let Some((name, value)) = table.u16().zip(table.u32()) {
            let id = name & 0x3FFF;
            self.simple.insert(id, value);
            if name & 0x8000 != 0 {
                let size = match ARRAYS.contains(&id) {
                    true => array_size(input.rest(), value as usize),
                    false => value as usize,
                };
                let size = size.min(input.len());
                if let Some(data) = input.take(size) {
                    self.complex.insert(id, data);
                }
            }
        }
    }

    pub fn number(&self, id: u16) -> Option<u32> {
        self.simple.get(&id).copied()
    }

    pub fn signed(&self, id: u16) -> Option<i32> {
        self.number(id).map(|value| value as i32)
    }

    /// Дробь с шестнадцатью двоичными знаками.
    pub fn fraction(&self, id: u16) -> Option<f64> {
        self.signed(id).map(|value| f64::from(value) / 65_536.0)
    }

    pub fn data(&self, id: u16) -> Option<&'a [u8]> {
        self.complex.get(&id).copied()
    }

    /// Строка UTF-16 с нулём в конце.
    pub fn text(&self, id: u16) -> Option<String> {
        let (words, _) = self.data(id)?.as_chunks::<2>();
        let words = words.iter().map(|word| u16::from_le_bytes(*word));
        let words: Vec<u16> = words.take_while(|word| *word != 0).collect();
        let text = String::from_utf16_lossy(&words);
        (!text.is_empty()).then_some(text)
    }

    /// Логическое свойство. Его значение действует, только если рядом стоит
    /// отметка, что оно задано.
    pub fn flag(&self, id: u16, bit: u32) -> Option<bool> {
        let value = self.number(id)?;
        (value >> (bit + 16) & 1 != 0).then_some(value >> bit & 1 != 0)
    }

    /// Добавляет свойства образца там, где своих нет.
    pub fn inherit(&mut self, other: &Properties<'a>) {
        for (id, value) in &other.simple {
            // Флаги складываются по битам: заданными бывают не все.
            if id & 0x3F == 0x3F {
                let own = self.simple.entry(*id).or_insert(0);
                let missing = (value >> 16) & !(*own >> 16);
                *own |= missing << 16 | value & missing;
            } else if !self.simple.contains_key(id) {
                self.simple.insert(*id, *value);
                if let Some(data) = other.complex.get(id) {
                    self.complex.insert(*id, data);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_array_without_its_head_in_the_size_does_not_shift_the_next() {
        let array = |own: u16, items: &[u8]| {
            let count = (items.len() / usize::from(own)) as u16;
            let head = [count, count, own].map(u16::to_le_bytes).concat();
            [head, items.to_vec()].concat()
        };
        let (vertices, segments) = (array(8, &[1; 16]), array(2, &[2; 4]));
        for head in [0, ARRAY_HEAD] {
            let mut data = Vec::new();
            for (id, own) in [(id::VERTICES, &vertices), (id::SEGMENTS, &segments)] {
                data.extend((id | 0x8000).to_le_bytes());
                data.extend(((own.len() - head) as u32).to_le_bytes());
            }
            data.extend([vertices.as_slice(), segments.as_slice()].concat());
            let record = Record {
                version: 3,
                instance: 2,
                kind: TABLES[0],
                data: &data,
                at: 0,
            };
            let mut own = Properties::default();
            own.add(&record);
            assert_eq!(own.data(id::VERTICES), Some(vertices.as_slice()));
            assert_eq!(own.data(id::SEGMENTS), Some(segments.as_slice()));
        }
    }
}
