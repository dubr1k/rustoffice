//! Шрифты презентации по номерам.

use ro_codecs::bytes::Put;
use ro_odraw::write::container;

use super::records::atom;
use crate::ids;

/// Больше шрифтов в документе не бывает.
const MAX_FONTS: usize = 128;
/// Имя вместе с нулём в конце.
const NAME: usize = 32;
/// Знаки этих шрифтов — не буквы.
const SYMBOLS: [&str; 5] = [
    "wingdings",
    "wingdings 2",
    "wingdings 3",
    "webdings",
    "symbol",
];

#[derive(Debug, Default)]
pub struct Fonts(Vec<String>);

impl Fonts {
    pub fn number(&mut self, name: &str) -> u16 {
        let mut known = self.0.iter();
        if let Some(place) = known.position(|own| own.eq_ignore_ascii_case(name)) {
            return place as u16;
        }
        if self.0.len() >= MAX_FONTS {
            return 0;
        }
        self.0.push(name.to_owned());
        self.0.len() as u16 - 1
    }

    pub fn write(&self) -> Vec<u8> {
        let mut output = Vec::new();
        for (number, name) in self.0.iter().enumerate() {
            let mut data = Vec::new();
            for unit in name.encode_utf16().take(NAME - 1) {
                data.put_u16(unit);
            }
            data.resize(NAME * 2, 0);
            let is_symbols = SYMBOLS.iter().any(|own| own.eq_ignore_ascii_case(name));
            // Набор знаков, встраивание, вид TrueType и ширина букв.
            data.put(&[if is_symbols { 2 } else { 0 }, 0, 4, 0x22]);
            output.put(&atom(ids::FONT, number as u16, &data));
        }
        container(ids::FONTS, 0, &output)
    }
}
