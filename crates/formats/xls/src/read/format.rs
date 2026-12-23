//! Оформление, которое добавляет правило: заданы в нём не все свойства.

use ro_codecs::bytes::Bytes;
use ro_sheets::{CellBorder, NumberFormat, RuleFormat};

use super::globals::Globals;
use crate::{look, text};

/// Длина блока шрифта.
const FONT: usize = 118;

pub(super) fn read(input: &mut Bytes, globals: &Globals) -> Option<RuleFormat> {
    let missing = input.u32()?;
    let more = input.u16()?;
    let has = |bit: u32| missing >> bit & 1 != 0;
    let is_set = |bit: u32| !has(bit);
    let color = |value: u32| globals.palette.color((value & 0x7F) as u16);
    let mut output = RuleFormat::default();
    if has(25) {
        if more & 1 != 0 {
            let size = usize::from(input.u16()?).checked_sub(2)?;
            let mut own = Bytes::new(input.take(size)?);
            if is_set(19) {
                output.number = text::long(&mut own).map(|code| NumberFormat::new(&code));
            }
        } else {
            input.skip(1)?;
            let id = input.u8()?;
            if is_set(19) {
                let code = globals.code(u16::from(id));
                output.number = code.map(|code| NumberFormat::new(code));
            }
        }
    }
    if has(26) {
        font(Bytes::new(input.take(FONT)?), globals, &mut output);
    }
    if has(27) {
        input.skip(8)?;
    }
    if has(28) {
        let (styles, colors) = (input.u32()?, input.u32()?);
        let mut side = |at: usize, bit: u32, line: u32, own: u32| {
            let line = look::line(line & 15).filter(|_| is_set(bit));
            output.borders[at] = line.map(|line| CellBorder {
                line,
                color: color(own),
            });
        };
        side(0, 10, styles, styles >> 16);
        side(1, 11, styles >> 4, styles >> 23);
        side(2, 12, styles >> 8, colors);
        side(3, 13, styles >> 12, colors >> 7);
    }
    if has(29) {
        let value = input.u32()?;
        let front = color(value >> 16).filter(|_| is_set(17));
        let back = color(value >> 23).filter(|_| is_set(18));
        let pattern = if is_set(16) { value >> 10 & 63 } else { 1 };
        // У сплошной заливки правила цвет стоит на месте фона.
        output.fill = match pattern {
            0 | 1 => back.or(front),
            pattern => look::mixed(pattern, front, back),
        };
    }
    if has(30) {
        input.skip(2)?;
    }
    Some(output)
}

fn font(mut input: Bytes, globals: &Globals, output: &mut RuleFormat) -> Option<()> {
    input.skip(68)?;
    let flags = input.u32()?;
    let weight = input.u16()?;
    input.skip(2)?;
    let underline = input.u8()?;
    input.skip(3)?;
    let color = input.i32()?;
    input.skip(4)?;
    // Отмеченное здесь осталось незаданным.
    let missing = input.u32()?;
    input.skip(4)?;
    let no_underline = input.u32()? != 0;
    let no_weight = input.u32()? != 0;
    if !no_weight {
        output.bold = Some(weight >= 600);
    }
    if missing & 2 == 0 {
        output.italic = Some(flags & 2 != 0);
    }
    if missing & 0x80 == 0 {
        output.strike = Some(flags & 0x80 != 0);
    }
    if !no_underline {
        output.underline = Some(underline != 0);
    }
    if let Ok(color) = u16::try_from(color) {
        output.color = globals.palette.color(color);
    }
    Some(())
}
