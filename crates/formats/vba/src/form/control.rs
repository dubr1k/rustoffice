//! Свойства отдельных элементов из потока `o`.

use ro_macros::{Control, ControlKind};

use super::block::Block;
use super::look;

/// Больше столбцов в списке не бывает.
const MAX_COLUMNS: u16 = 256;

/// Дополняет элемент его свойствами. `None` — данные оборваны.
pub fn fill(own: &mut Control, data: &[u8]) -> Option<()> {
    match own.kind {
        ControlKind::Label => label(own, data),
        ControlKind::CommandButton => button(own, data),
        ControlKind::TextBox
        | ControlKind::ListBox
        | ControlKind::ComboBox
        | ControlKind::CheckBox
        | ControlKind::OptionButton
        | ControlKind::ToggleButton => field(own, data),
        ControlKind::Image => image(own, data),
        ControlKind::ScrollBar => scroll(own, data),
        ControlKind::SpinButton => spin(own, data),
        ControlKind::TabStrip => tabs(own, data),
        ControlKind::Frame | ControlKind::MultiPage | ControlKind::Page | ControlKind::Unknown => {
            None
        }
    }
}

fn resize(own: &mut Control, size: Option<[i32; 2]>) {
    if let Some([width, height]) = size {
        own.placement.width = look::points(width);
        own.placement.height = look::points(height);
    }
}

/// Общие признаки: включён, заперт, несколько строк.
fn flags(own: &mut Control, flags: Option<u32>) {
    if let Some(flags) = flags {
        own.is_enabled = flags & 1 << 1 != 0;
        own.is_locked = flags & 1 << 2 != 0;
        own.is_multiline = flags >> 31 != 0;
    }
}

/// Шрифт идёт после рисунков, если они есть. Возвращает остаток за ним.
fn font<'a>(own: &mut Control, mut rest: &'a [u8], pictures: usize) -> Option<&'a [u8]> {
    for _ in 0..pictures {
        rest = look::skip_picture(rest)?;
    }
    let (font, rest) = look::text(rest)?;
    own.font = font;
    Some(rest)
}

/// Ширина столбцов списка. Отрицательная значит, что её выбирает программа.
fn widths(own: &mut Control, mut rest: &[u8], count: u16) -> Option<()> {
    for _ in 0..count.min(MAX_COLUMNS) {
        let (mut block, next) = Block::open(rest, false)?;
        let width = block.u32(0)?.map(u32::cast_signed);
        let width = width.filter(|width| *width >= 0);
        own.widths.push(width.map(look::points));
        rest = next;
    }
    Some(())
}

fn button(own: &mut Control, data: &[u8]) -> Option<()> {
    let (mut block, rest) = Block::open(data, false)?;
    own.color = block.u32(0)?.and_then(look::color);
    own.background = block.u32(1)?.and_then(look::color);
    flags(own, block.u32(2)?);
    let caption = block.size(3)?;
    block.u32(4)?;
    block.u8(6)?;
    for bit in [7, 8, 10] {
        block.u16(bit)?;
    }
    block.align();
    own.caption = block.text(caption)?;
    resize(own, block.pair(5)?);
    let pictures = [7, 10].into_iter().filter(|bit| block.has(*bit)).count();
    font(own, rest, pictures).map(|_| ())
}

fn label(own: &mut Control, data: &[u8]) -> Option<()> {
    let (mut block, rest) = Block::open(data, false)?;
    own.color = block.u32(0)?.and_then(look::color);
    own.background = block.u32(1)?.and_then(look::color);
    flags(own, block.u32(2)?);
    let caption = block.size(3)?;
    block.u32(4)?;
    block.u8(6)?;
    block.u32(7)?;
    for bit in [8, 9, 10, 11, 12] {
        block.u16(bit)?;
    }
    block.align();
    own.caption = block.text(caption)?;
    resize(own, block.pair(5)?);
    let pictures = [10, 12].into_iter().filter(|bit| block.has(*bit)).count();
    font(own, rest, pictures).map(|_| ())
}

/// Поле, список, флажок и переключатель хранятся одинаково.
fn field(own: &mut Control, data: &[u8]) -> Option<()> {
    let (mut block, rest) = Block::open(data, true)?;
    flags(own, block.u32(0)?);
    own.background = block.u32(1)?.and_then(look::color);
    own.color = block.u32(2)?.and_then(look::color);
    own.limit = block.u32(3)?.unwrap_or_default();
    block.u8(4)?;
    block.u8(5)?;
    let style = block.u8(6)?.unwrap_or(1);
    own.is_strict = style == 7;
    own.kind = match style {
        2 => ControlKind::ListBox,
        3 | 7 => ControlKind::ComboBox,
        4 => ControlKind::CheckBox,
        5 => ControlKind::OptionButton,
        6 => ControlKind::ToggleButton,
        _ => ControlKind::TextBox,
    };
    block.u8(7)?;
    let mask = block.u16(9)?.map(u32::from);
    own.password = mask.filter(|own| *own != 0).and_then(char::from_u32);
    block.u32(10)?;
    own.bound = block.u16(11)?.unwrap_or(1);
    block.u16(12)?;
    own.columns = block.u16(13)?.unwrap_or(1);
    block.u16(14)?;
    let described = block.u16(15)?.unwrap_or_default();
    for bit in [16, 17, 18, 20] {
        block.u8(bit)?;
    }
    own.is_multiple = block.u8(21)?.is_some_and(|own| own != 0);
    let value = block.size(22)?;
    let caption = block.size(23)?;
    block.skip(&[24, 25, 26])?;
    for bit in [27, 28, 29] {
        block.u16(bit)?;
    }
    let group = block.size(32)?;
    block.align();
    resize(own, block.pair(8)?);
    own.value = block.text(value)?;
    own.caption = block.text(caption)?;
    own.group = block.text(group)?;
    let pictures = [27, 28].into_iter().filter(|bit| block.has(*bit)).count();
    let rest = font(own, rest, pictures)?;
    // Без ширины столбцов список всё равно можно показать.
    let _ = widths(own, rest, described);
    Some(())
}

fn image(own: &mut Control, data: &[u8]) -> Option<()> {
    let (mut block, _) = Block::open(data, false)?;
    block.u32(3)?;
    own.background = block.u32(4)?.and_then(look::color);
    for bit in [5, 6, 7, 8] {
        block.u8(bit)?;
    }
    block.u16(10)?;
    block.u8(11)?;
    flags(own, block.u32(13)?);
    block.u16(14)?;
    block.align();
    resize(own, block.pair(9)?);
    Some(())
}

/// Шаг полосы прокрутки или счётчика.
fn step(own: Option<u32>) -> i32 {
    own.map_or(1, u32::cast_signed)
}

fn scroll(own: &mut Control, data: &[u8]) -> Option<()> {
    let (mut block, _) = Block::open(data, false)?;
    own.color = block.u32(0)?.and_then(look::color);
    own.background = block.u32(1)?.and_then(look::color);
    flags(own, block.u32(2)?);
    block.u8(4)?;
    let least = block.u32(5)?.map_or(0, u32::cast_signed);
    let most = block.u32(6)?.map_or(32_767, u32::cast_signed);
    own.position = block.u32(7)?.map_or(0, u32::cast_signed);
    own.range = Some([least, most]);
    block.skip(&[9, 10])?;
    own.steps = [step(block.u32(11)?), step(block.u32(12)?)];
    block.u32(13)?;
    block.u16(14)?;
    block.u32(15)?;
    block.u16(16)?;
    block.align();
    resize(own, block.pair(3)?);
    Some(())
}

fn spin(own: &mut Control, data: &[u8]) -> Option<()> {
    let (mut block, _) = Block::open(data, false)?;
    own.color = block.u32(0)?.and_then(look::color);
    own.background = block.u32(1)?.and_then(look::color);
    flags(own, block.u32(2)?);
    let least = block.u32(5)?.map_or(0, u32::cast_signed);
    let most = block.u32(6)?.map_or(100, u32::cast_signed);
    own.position = block.u32(7)?.map_or(0, u32::cast_signed);
    own.range = Some([least, most]);
    block.skip(&[8, 9])?;
    own.steps[0] = step(block.u32(10)?);
    block.skip(&[11, 12])?;
    block.u16(13)?;
    block.u8(14)?;
    block.align();
    resize(own, block.pair(3)?);
    Some(())
}

fn tabs(own: &mut Control, data: &[u8]) -> Option<()> {
    let (mut block, _) = Block::open(data, false)?;
    own.position = block.u32(0)?.map_or(0, u32::cast_signed);
    own.background = block.u32(1)?.and_then(look::color);
    own.color = block.u32(2)?.and_then(look::color);
    let titles = block.size(5)?;
    block.u8(6)?;
    block.skip(&[8, 9, 11, 12, 15, 17])?;
    flags(own, block.u32(18)?);
    block.skip(&[20, 21, 22, 23])?;
    block.u16(24)?;
    block.align();
    resize(own, block.pair(4)?);
    own.tabs = block.texts(titles)?;
    Some(())
}
