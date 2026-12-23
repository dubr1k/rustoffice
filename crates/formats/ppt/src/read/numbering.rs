//! Нумерация абзацев: её добавил PowerPoint 2000 отдельными данными.

use ro_codecs::bytes::Bytes;
use ro_odraw::Record;
use ro_slides::{Bullet, Count, Digits};

use super::{passage, tagged};
use crate::ids;

/// Участки текста с нумерацией. `marks` — концы участков и номер описания в
/// каждом.
pub(super) fn read(data: &Record, marks: &[(usize, u8)]) -> Vec<(usize, Option<Bullet>)> {
    let own = tagged(data, "___PPT9").and_then(|own| own.child(ids::NUMBERING));
    own.map(|own| spans(&own, marks)).unwrap_or_default()
}

/// То же из самой записи с описаниями.
pub(super) fn spans(own: &Record, marks: &[(usize, u8)]) -> Vec<(usize, Option<Bullet>)> {
    let mut input = own.input();
    let items: Vec<Option<Bullet>> = std::iter::from_fn(|| item(&mut input)).collect();
    let mut output: Vec<(usize, Option<Bullet>)> = Vec::new();
    let mut next = 0;
    let mut last = None;
    for (end, mark) in marks {
        if last == Some(*mark) {
            // Соседи с одним номером пользуются одним описанием.
            if let Some(own) = output.last_mut() {
                own.0 = *end;
            }
            continue;
        }
        last = Some(*mark);
        // Номера идут по кругу до шестнадцати, лишние описания пропускаются.
        while next < items.len() && next % 16 != usize::from(*mark) {
            next += 1;
        }
        output.push((*end, items.get(next).cloned().flatten()));
        next += 1;
    }
    output
}

/// Нумерация абзаца, который начинается этим знаком.
pub(super) fn at(runs: &[(usize, Option<Bullet>)], place: usize) -> Option<Bullet> {
    passage::at(runs, place).cloned().flatten()
}

fn item(input: &mut Bytes) -> Option<Option<Bullet>> {
    let mask = input.u32()?;
    let has = |bit: u32| mask >> bit & 1 != 0;
    if has(23) {
        input.skip(2)?;
    }
    let is_on = if has(25) { input.u16()? != 0 } else { false };
    let scheme = if has(24) {
        Some((input.u16()?, input.i16()?))
    } else {
        None
    };
    // Дальше символы: у них здесь только номер.
    if input.u32()? & 0x10_0000 != 0 {
        input.skip(4)?;
    }
    let mask = input.u32()?;
    let flags = [0, 1, 2, 6].iter().filter(|bit| mask >> *bit & 1 != 0);
    input.skip(flags.count() * 2)?;
    if mask >> 5 & 1 != 0 {
        input.skip(4)?;
    }
    if mask >> 9 & 1 != 0 {
        let count = input.u32()? as usize;
        input.skip(count.checked_mul(4)?)?;
    }
    let (scheme, start) = scheme.unwrap_or((3, 1));
    let sample = match scheme {
        0 | 1 | 3 | 6 | 7 => "%.",
        4 | 8 | 10 | 12 | 14 => "(%)",
        2 | 5 | 9 | 11 | 15 => "%)",
        _ => "%",
    };
    let own = Count {
        sample: sample.to_owned(),
        digits: match scheme {
            0 | 8 | 9 => Digits::SmallLetters,
            1 | 10 | 11 => Digits::Letters,
            4..=6 => Digits::SmallRoman,
            7 | 14 | 15 => Digits::Roman,
            _ => Digits::Arabic,
        },
        start: u32::try_from(start).unwrap_or(1).max(1),
    };
    Some(is_on.then_some(Bullet::Number(own)))
}
