//! Строки книги: по байту на знак, если этого хватает.

use ro_codecs::bytes::Put;

/// Нужны ли знакам два байта.
pub fn is_wide(units: &[u16]) -> bool {
    units.iter().any(|unit| *unit > 0xFF)
}

/// Первые `limit` единиц текста без половины последнего знака.
pub fn units(text: &str, limit: usize) -> Vec<u16> {
    let mut output: Vec<u16> = text.encode_utf16().take(limit).collect();
    if output.len() == limit && matches!(output.last(), Some(0xD800..=0xDBFF)) {
        output.pop();
    }
    output
}

/// Признак ширины и знаки.
pub fn plain(units: &[u16], output: &mut Vec<u8>) {
    let is_wide = is_wide(units);
    output.put_u8(u8::from(is_wide));
    for unit in units {
        if is_wide {
            output.put_u16(*unit);
        } else {
            output.put_u8(*unit as u8);
        }
    }
}

/// Строка с двухбайтовой длиной.
pub fn long(text: &str, limit: usize, output: &mut Vec<u8>) {
    let units = units(text, limit);
    output.put_u16(units.len() as u16);
    plain(&units, output);
}

/// Строка с однобайтовой длиной.
pub fn short(text: &str, output: &mut Vec<u8>) {
    let units = units(text, 255);
    output.put_u8(units.len() as u8);
    plain(&units, output);
}
