//! Надпись встроенным шрифтом: разбиение на строки и контуры букв.
//!
//! Шрифт поставляется с программой, поэтому окно, CLI и MCP получают одни и те
//! же строки на любом компьютере. Размеры в пунктах, ось Y направлена вниз.

mod outline;
mod wrap;

use std::sync::LazyLock;

use skrifa::{Font, GlyphId};

pub use outline::{Path, outline};
pub use wrap::wrap;

/// Файл шрифта Ubuntu Light. Есть латиница, кириллица и греческий.
pub const FONT: &[u8] = epaint_default_fonts::UBUNTU_LIGHT;

/// Высота строки и место базовой линии в долях кегля.
const LINE: f32 = 1.2;
const BASE: f32 = 0.97;

static LOADED: LazyLock<Option<Font>> = LazyLock::new(|| Font::new(FONT, 0));

pub fn line_height(size: f32) -> f32 {
    size * LINE
}

/// Расстояние от верха строки до базовой линии.
pub fn baseline(size: f32) -> f32 {
    size * BASE
}

/// Первый символ, которого нет в шрифте.
pub fn missing(text: &str) -> Option<char> {
    let mut symbols = text.chars();
    symbols.find(|symbol| !is_break(*symbol) && glyph(*symbol).is_none())
}

/// Номер буквы в файле шрифта.
pub fn glyph_number(symbol: char) -> Option<u16> {
    u16::try_from(glyph(symbol)?.to_u32()).ok()
}

/// Ширина строки без переносов.
pub fn width(text: &str, size: f32) -> f32 {
    text.chars().map(|symbol| advance(symbol, size)).sum()
}

fn is_break(symbol: char) -> bool {
    matches!(symbol, '\n' | '\r')
}

/// Символ, которым рисуется этот. Табуляция и неразрывный пробел — пробелы.
fn drawn(symbol: char) -> char {
    match symbol {
        '\t' | '\u{A0}' | '\u{202F}' => ' ',
        symbol => symbol,
    }
}

fn glyph(symbol: char) -> Option<GlyphId> {
    let font = LOADED.as_ref()?;
    let found = font.charmap().map_unicode(drawn(symbol))?;
    (found != GlyphId::NOTDEF).then_some(found)
}

fn advance(symbol: char, size: f32) -> f32 {
    let (Some(font), Some(glyph)) = (LOADED.as_ref(), glyph(symbol)) else {
        return 0.0;
    };
    let unit = size / f32::from(font.units_per_em());
    let count = if symbol == '\t' { 4.0 } else { 1.0 };
    font.glyph_metrics().h_advance(glyph) * unit * count
}
