//! Цвета, шрифты и рисунки элементов.

use ro_codecs::bytes::Bytes;
use ro_macros::Font;

use super::block::Block;

/// Описание шрифта по образцу OLE.
const STANDARD_FONT: [u8; 16] = [
    0x03, 0x52, 0xE3, 0x0B, 0x91, 0x8F, 0xCE, 0x11, 0x9D, 0xE3, 0x00, 0xAA, 0x00, 0x4B, 0xB8, 0x51,
];

/// Единицы OLE — сотые доли миллиметра.
pub fn points(own: i32) -> f64 {
    f64::from(own) * 72.0 / 2540.0
}

/// Цвет: RGB или номер системного цвета обычной светлой темы.
pub fn color(own: u32) -> Option<[u8; 3]> {
    if own >> 24 != 0x80 {
        let [red, green, blue, _] = own.to_le_bytes();
        return Some([red, green, blue]);
    }
    let color = match own & 0xFF {
        // Поле ввода, окно меню.
        0x05 | 0x04 | 0x14 => [255, 255, 255],
        // Текст.
        0x06 | 0x07 | 0x08 | 0x12 | 0x13 | 0x17 => [0, 0, 0],
        // Выделение и текст на нём.
        0x0D => [0, 120, 215],
        0x0E => [255, 255, 255],
        // Поверхность кнопок и окон.
        0x0F | 0x0B | 0x16 => [240, 240, 240],
        0x10 | 0x0C => [160, 160, 160],
        0x11 => [109, 109, 109],
        0x18 => [255, 255, 225],
        _ => return None,
    };
    Some(color)
}

/// Свойства текста элемента. Возвращает остаток за ними.
pub fn text(data: &[u8]) -> Option<(Font, &[u8])> {
    let (mut block, rest) = Block::open(data, false)?;
    let name = block.size(0)?;
    let effects = block.u32(1)?.unwrap_or_default();
    let height = block.u32(2)?.unwrap_or(160);
    block.u8(4)?;
    block.u8(5)?;
    block.u8(6)?;
    let weight = block.u16(7)?.unwrap_or(400);
    block.align();
    let font = Font {
        name: block.text(name)?,
        size: f64::from(height) / 20.0,
        is_bold: effects & 1 != 0 || weight >= 700,
        is_italic: effects & 2 != 0,
        is_underlined: effects & 4 != 0,
    };
    Some((font, rest))
}

/// Пропускает шрифт с видом объекта впереди.
pub fn skip_font(data: &[u8]) -> Option<&[u8]> {
    let (class, rest) = data.split_first_chunk::<16>()?;
    if *class != STANDARD_FONT {
        return text(rest).map(|(_, rest)| rest);
    }
    let mut input = Bytes::new(rest);
    // Версия, набор знаков, начертание, толщина и высота.
    input.skip(10)?;
    let length = usize::from(input.u8()?);
    input.skip(length)?;
    Some(input.rest())
}

/// Пропускает рисунок. Он остаётся в файле, но не показывается.
pub fn skip_picture(data: &[u8]) -> Option<&[u8]> {
    let mut input = Bytes::new(data);
    input.skip(20)?;
    let size = input.u32()? as usize;
    input.skip(size)?;
    Some(input.rest())
}
