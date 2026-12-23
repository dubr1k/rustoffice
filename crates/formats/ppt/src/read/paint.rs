//! Цвета и картинки страницы для фигур.

use ro_odraw::{Paint, Record};

use super::levels::Scheme;
use crate::ids;

/// Схема, если в файле её нет.
pub(super) const USUAL: Scheme = [
    [0xFF, 0xFF, 0xFF],
    [0x00, 0x00, 0x00],
    [0x80, 0x80, 0x80],
    [0x00, 0x00, 0x00],
    [0xBB, 0xE0, 0xE3],
    [0x33, 0x33, 0x99],
    [0x00, 0x99, 0x99],
    [0x99, 0xCC, 0x00],
];

pub(super) struct Palette<'r> {
    pub scheme: &'r Scheme,
    /// Имя картинки, которой залита фигура.
    pub picture: Option<String>,
}

impl Paint for Palette<'_> {
    fn scheme(&self, index: u8) -> Option<[u8; 3]> {
        self.scheme.get(usize::from(index)).copied()
    }

    fn picture(&self, _: u32) -> Option<String> {
        self.picture.clone()
    }
}

/// Цвета страницы. Рядом бывают и запасные схемы с другим номером.
pub(super) fn scheme(page: &Record) -> Option<Scheme> {
    let mut own = page.children();
    let own = own.find(|own| own.kind == ids::SCHEME && own.instance == 1)?;
    let mut input = own.input();
    let mut output = USUAL;
    for color in &mut output {
        let [red, green, blue, _] = input.array()?;
        *color = [red, green, blue];
    }
    Some(output)
}
