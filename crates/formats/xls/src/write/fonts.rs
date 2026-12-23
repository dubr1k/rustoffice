//! Шрифты книги.

use std::collections::HashMap;

use ro_codecs::bytes::Put;
use ro_figures::Style;
use ro_ledger::{Font, Script, Underline};
use ro_shapes::Theme;

use super::colors::Colors;
use super::stream::Stream;
use super::text;
use crate::ids;

const MAX_FONTS: usize = 510;
/// Автоматический цвет текста.
const AUTOMATIC: u16 = 0x7FFF;

pub struct Fonts {
    list: Vec<Font>,
    known: HashMap<String, u16>,
}

impl Fonts {
    /// Обычный шрифт записан четырежды: так начинается каждая книга.
    pub fn new(usual: &Font) -> Self {
        Self {
            list: vec![usual.clone(); 4],
            known: HashMap::from([(format!("{usual:?}"), 0)]),
        }
    }

    /// Номер шрифта. Четвёртого в книгах не бывает. `None` — мест больше нет.
    pub fn index(&mut self, font: &Font) -> Option<u16> {
        let key = format!("{font:?}");
        if let Some(index) = self.known.get(&key) {
            return Some(*index);
        }
        if self.list.len() >= MAX_FONTS {
            return None;
        }
        self.list.push(font.clone());
        let index = self.list.len() as u16;
        self.known.insert(key, index);
        Some(index)
    }

    pub fn put(&self, colors: &mut Colors, output: &mut Stream) {
        for font in &self.list {
            let mut data = Vec::new();
            data.put_u16((font.size.clamp(1.0, 409.0) * 20.0).round() as u16);
            data.put_u16(u16::from(font.italic) << 1 | u16::from(font.strike) << 3);
            data.put_u16(font.color.map_or(AUTOMATIC, |color| colors.index(color)));
            data.put_u16(if font.bold { 700 } else { 400 });
            data.put_u16(match font.script {
                Script::Normal => 0,
                Script::Above => 1,
                Script::Below => 2,
            });
            data.put_u8(match font.underline {
                Underline::None => 0,
                Underline::Single => 1,
                Underline::Double => 2,
            });
            // Семейство неизвестно, набор знаков выбирает программа.
            data.put(&[0, 1, 0]);
            let name = text::units(&font.name, 31);
            data.put_u8(name.len() as u8);
            text::plain(&name, &mut data);
            output.put(ids::FONT, &data);
        }
    }
}

/// Шрифт текста внутри фигуры.
pub fn of_style(style: &Style, theme: &Theme, usual: &Font) -> Font {
    Font {
        name: style.font.clone().unwrap_or_else(|| usual.name.clone()),
        size: f64::from(style.size) / 100.0,
        bold: style.bold,
        italic: style.italic,
        underline: match style.underline {
            true => Underline::Single,
            false => Underline::None,
        },
        strike: style.strike,
        script: Script::Normal,
        color: style.color.as_ref().map(|color| {
            let [red, green, blue, _] = color.resolve(theme);
            [red, green, blue]
        }),
    }
}
