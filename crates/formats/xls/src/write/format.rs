//! Оформление, которое добавляет правило.

use ro_codecs::bytes::Put;
use ro_sheets::RuleFormat;

use super::colors::{Colors, full};
use super::{looks, text};

/// Цвет линии, который выбирает программа.
const AUTOMATIC: u32 = 0x40;

/// Какие части оформления записаны.
const NUMBER: u32 = 1 << 25;
const FONT: u32 = 1 << 26;
const BORDERS: u32 = 1 << 28;
const FILL: u32 = 1 << 29;

/// Оформление с цветами палитры и точные цвета, если палитры не хватило.
pub struct Format {
    pub data: Vec<u8>,
    exact: Vec<(u16, [u8; 3])>,
}

pub fn encode(own: &RuleFormat, colors: &mut Colors) -> Format {
    // Поднятый признак означает, что свойство не задано.
    let mut missing = 0x801F_FFFF_u32;
    let mut more = 0_u16;
    let mut data = Vec::new();
    let mut exact = Vec::new();
    let mut color = |value: [u8; 3], kind: u16| {
        let index = colors.index(value);
        if !colors.is_exact(index, value) {
            exact.push((kind, value));
        }
        u32::from(index)
    };
    if let Some(number) = &own.number {
        missing = missing & !(1 << 19) | NUMBER;
        more |= 1;
        let mut code = Vec::new();
        text::long(number.code(), 255, &mut code);
        data.put_u16(code.len() as u16 + 2);
        data.put(&code);
    }
    let has_font = [own.bold, own.italic, own.underline, own.strike]
        .iter()
        .any(Option::is_some);
    if has_font || own.color.is_some() {
        missing |= FONT;
        // Имя шрифта не меняется.
        data.put(&[0; 64]);
        data.put_i32(-1);
        let is = |value: Option<bool>| value == Some(true);
        data.put_u32(u32::from(is(own.italic)) << 1 | u32::from(is(own.strike)) << 7);
        data.put_u16(if is(own.bold) { 700 } else { 400 });
        data.put_u16(0);
        data.put(&[u8::from(is(own.underline)), 0, 0, 0]);
        data.put_i32(own.color.map_or(-1, |value| color(value, 0x0D) as i32));
        data.put_u32(0);
        let is_missing = |value: Option<bool>| u32::from(value.is_none());
        data.put_u32(is_missing(own.italic) << 1 | is_missing(own.strike) << 7);
        data.put_u32(1);
        data.put_u32(is_missing(own.underline));
        data.put_u32(is_missing(own.bold));
        data.put_u32(0);
        data.put_i32(-1);
        data.put_i32(-1);
        data.put_u16(1);
    }
    if own.borders.iter().any(Option::is_some) {
        missing |= BORDERS;
        let mut parts = [[0_u32; 2]; 4];
        // Стороны идут так же, как в самой записи: слева, справа, сверху, снизу.
        for (index, side) in own.borders.iter().enumerate() {
            if let Some(side) = side {
                missing &= !(1 << (10 + index));
                let value = side.color.map_or(AUTOMATIC, |value| color(value, 0));
                parts[index] = [looks::line(side.line), value];
            }
        }
        let [left, right, top, bottom] = parts;
        data.put_u32(
            left[0]
                | right[0] << 4
                | top[0] << 8
                | bottom[0] << 12
                | left[1] << 16
                | right[1] << 23,
        );
        data.put_u32(top[1] | bottom[1] << 7);
    }
    if let Some(fill) = own.fill {
        // У сплошной заливки правила цвет стоит на месте фона.
        missing = missing & !(1 << 18) | FILL;
        data.put_u32(1 << 10 | color(fill, 0x05) << 23);
    }
    let mut output = Vec::new();
    output.put_u32(missing);
    output.put_u16(more);
    output.put(&data);
    // Точных цветов границ правило не хранит.
    exact.retain(|(kind, _)| *kind != 0);
    Format {
        data: output,
        exact,
    }
}

impl Format {
    pub fn has_exact(&self) -> bool {
        !self.exact.is_empty()
    }

    /// Оформление вместе с точными цветами и его длиной.
    pub fn put_whole(&self, output: &mut Vec<u8>) {
        let mut data = self.data.clone();
        if self.has_exact() {
            data.put(&[0; 6]);
            data.put_u16(self.exact.len() as u16);
            for (kind, value) in &self.exact {
                data.put_u16(*kind);
                data.put_u16(20);
                full(*value, &mut data);
            }
        }
        output.put_u32(data.len() as u32);
        output.put(&data);
    }
}
