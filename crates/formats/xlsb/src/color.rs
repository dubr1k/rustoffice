//! Цвет: из палитры, темы или составляющих, с осветлением.

use ro_codecs::bytes::{Bytes, Put};

use crate::xml::{Element, Tag};

const TINT: f64 = 32_767.0;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Base {
    Auto,
    Indexed(u8),
    Rgb([u8; 4]),
    Theme(u8),
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Color {
    base: Base,
    tint: f64,
}

impl Color {
    /// `Some(None)` — цвет не задан.
    #[allow(clippy::option_option)]
    pub fn read(input: &mut Bytes) -> Option<Option<Self>> {
        let kind = input.u8()? >> 1;
        let index = input.u8()?;
        let tint = f64::from(input.i16()?) / TINT;
        let [red, green, blue, alpha] = input.array()?;
        let base = match kind {
            0 => Base::Auto,
            1 => Base::Indexed(index),
            2 => Base::Rgb([alpha, red, green, blue]),
            3 => Base::Theme(index),
            _ => return Some(None),
        };
        Some(Some(Self { base, tint }))
    }

    pub fn put(color: Option<Self>, output: &mut Vec<u8>) {
        let Some(color) = color else {
            return output.put(&[0; 8]);
        };
        let (kind, index, rgb) = match color.base {
            Base::Auto => (0, 0, [0, 0, 0, 0xFF]),
            Base::Indexed(index) => (1, index, [0, 0, 0, 0xFF]),
            Base::Rgb([alpha, red, green, blue]) => (2, 0, [red, green, blue, alpha]),
            Base::Theme(index) => (3, index, [0, 0, 0, 0xFF]),
        };
        // Составляющие действуют, только если цвет задан ими.
        output.put(&[kind << 1 | u8::from(kind == 2), index]);
        output.put_u16((color.tint.clamp(-1.0, 1.0) * TINT).round() as i16 as u16);
        output.put(&rgb);
    }

    pub fn is_auto(self) -> bool {
        self.base == Base::Auto
    }

    /// Цвет, который обязан быть в записи: без своего ставится обычный.
    pub fn put_required(color: Option<Self>, output: &mut Vec<u8>) {
        let auto = Self {
            base: Base::Auto,
            tint: 0.0,
        };
        Self::put(color.or(Some(auto)), output);
    }

    pub fn write(self, name: &'static str, output: &mut String) {
        let tag = Tag::new(name);
        let tag = match self.base {
            Base::Auto => tag.with("auto", 1),
            Base::Indexed(index) => tag.with("indexed", index),
            Base::Rgb([alpha, red, green, blue]) => tag.with(
                "rgb",
                format_args!("{alpha:02X}{red:02X}{green:02X}{blue:02X}"),
            ),
            Base::Theme(index) => tag.with("theme", index),
        };
        let tint = (self.tint != 0.0).then(|| crate::xml::number(self.tint));
        tag.maybe("tint", tint).empty(output);
    }

    pub fn of(element: Element) -> Option<Self> {
        let base = if let Some(rgb) = element.attribute("rgb") {
            Base::Rgb(components(&rgb)?)
        } else if let Some(index) = element.number("theme") {
            Base::Theme(index)
        } else if let Some(index) = element.number("indexed") {
            Base::Indexed(index)
        } else if element.flag("auto", false) {
            Base::Auto
        } else {
            return None;
        };
        Some(Self {
            base,
            tint: element.number("tint").unwrap_or(0.0),
        })
    }
}

/// Запись `AARRGGBB` или `RRGGBB`.
pub fn components(text: &str) -> Option<[u8; 4]> {
    let value = u32::from_str_radix(text, 16).ok()?;
    match text.len() {
        8 => Some(value.to_be_bytes()),
        6 => Some((value | 0xFF00_0000).to_be_bytes()),
        _ => None,
    }
}
