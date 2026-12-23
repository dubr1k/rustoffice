//! Описания списков и ссылки на них. На каждый список приходится одна ссылка.

use ro_codecs::bytes::Put;
use ro_manuscript::{Level, List, Manuscript, Marker, TextLook};

use super::look;
use super::names::Names;
use super::paragraph::MAX_LISTS;
use super::prls::Prls;
use super::styles::Slots;

/// Уровень ни с каким стилем не связан.
const NO_STYLE: u16 = 0x0FFF;
const BULLET: u16 = 0x2022;
/// Место номера в тексте отметки измеряется одним байтом.
const MAX_TEXT: usize = 250;

fn count(manuscript: &Manuscript) -> usize {
    manuscript.lists.len().min(MAX_LISTS)
}

/// Описания списков и отдельно их уровни: в оглавлении считаются только
/// описания.
pub fn descriptions(manuscript: &Manuscript, slots: &Slots, names: &mut Names) -> [Vec<u8>; 2] {
    let (mut heads, mut levels) = (Vec::new(), Vec::new());
    let styles = slots.of_lists(manuscript);
    let count = count(manuscript);
    heads.put_u16(count as u16);
    for (index, list) in manuscript.lists.iter().take(count).enumerate() {
        heads.put_u32(index as u32 + 1);
        heads.put_u32(index as u32 + 1);
        for place in 0..List::LEVELS {
            let style = styles.get(&(index, place)).copied();
            heads.put_u16(style.unwrap_or(NO_STYLE));
        }
        heads.put_u16(0);
        for place in 0..List::LEVELS {
            let own = list.levels.get(usize::from(place));
            let spare = Level {
                marker: Marker::None,
                start: 1,
                ..Level::default()
            };
            level(own.unwrap_or(&spare), place, slots, names, &mut levels);
        }
    }
    [heads, levels]
}

pub fn references(manuscript: &Manuscript) -> Vec<u8> {
    let mut output = Vec::new();
    let count = count(manuscript);
    output.put_u32(count as u32);
    for index in 0..count {
        output.put_u32(index as u32 + 1);
        output.put(&[0; 12]);
    }
    // Место первого абзаца неизвестно.
    for _ in 0..count {
        output.put_u32(u32::MAX);
    }
    output
}

fn level(own: &Level, place: u8, slots: &Slots, names: &mut Names, output: &mut Vec<u8>) {
    let (units, numbers) = text(own, place);
    let mut indents = Prls::default();
    indents.length(0x840F, own.start_indent);
    indents.length(0x8411, own.first_indent);
    let look = TextLook {
        style: None,
        revision: None,
        ..own.look.clone()
    };
    let look = look::text(&look, names, slots);
    output.put_u32(own.start.min(0x7FFF));
    output.put_u8(own.marker.number());
    output.put_u8(0);
    let mut places = [0; 9];
    places
        .iter_mut()
        .zip(&numbers)
        .for_each(|(own, place)| *own = *place);
    output.put(&places);
    // После номера стоит табуляция.
    output.put(&[0; 9]);
    output.put(&[look.0.len() as u8, indents.0.len() as u8, 0, 0]);
    output.put(&indents.0);
    output.put(&look.0);
    output.put_u16(units.len() as u16);
    units.iter().for_each(|unit| output.put_u16(*unit));
}

/// Текст отметки и места номеров в нём, считая с единицы.
fn text(own: &Level, place: u8) -> (Vec<u16>, Vec<u8>) {
    if own.marker == Marker::Bullet {
        let mut units = own.text.encode_utf16();
        // Отметка — ровно один знак, пара заменителей в неё не помещается.
        let unit = match (units.next(), units.next()) {
            (Some(unit), _) if !(0xD800..0xE000).contains(&unit) && unit >= 0x20 => unit,
            _ => BULLET,
        };
        return (vec![unit], Vec::new());
    }
    let (mut units, mut numbers) = (Vec::new(), Vec::new());
    let mut rest = own.text.chars().peekable();
    while let Some(symbol) = rest.next() {
        if units.len() >= MAX_TEXT {
            break;
        }
        let level = rest.peek().and_then(|next| next.to_digit(10));
        match (symbol, level) {
            ('%', Some(level @ 1..=9)) => {
                rest.next();
                let level = level as u8 - 1;
                let is_known = own.marker != Marker::None && level <= place;
                if is_known && numbers.len() < usize::from(place) + 1 {
                    units.push(u16::from(level));
                    numbers.push(units.len() as u8);
                }
            }
            _ if symbol.is_control() => {}
            _ => units.extend_from_slice(symbol.encode_utf16(&mut [0; 2])),
        }
    }
    (units, numbers)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_keeps_text_and_places_of_numbers() {
        let own = Level {
            marker: Marker::Decimal,
            text: "(%1.%2)".to_owned(),
            ..Level::default()
        };
        let (units, places) = text(&own, 1);
        assert_eq!(units, [0x28, 0, 0x2E, 1, 0x29]);
        assert_eq!(places, [2, 4]);
        // Номер более глубокого уровня здесь недопустим.
        assert_eq!(text(&own, 0).1, [2]);
    }
}
