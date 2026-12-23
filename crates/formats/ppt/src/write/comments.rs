//! Примечания слайда: их добавил PowerPoint 2002 отдельными данными.

use ro_codecs::bytes::Put;
use ro_odraw::write::container;
use ro_slides::Slide;

use super::records::{atom, string, tagged};
use super::steps::units;
use crate::ids;

const MAX_TEXT: usize = 32_000;
const MAX_AUTHOR: usize = 52;
const MAX_INITIALS: usize = 9;

/// Второе значение — у обсуждений были ответы.
pub fn write(slide: &Slide) -> (Vec<u8>, bool) {
    let mut data = Vec::new();
    let mut index = 0_u32;
    for comment in &slide.comments {
        let (x, y) = comment.place(slide);
        for remark in comment.thread.remarks() {
            let author = remark.signature.author.as_str();
            let mut own = string(0, author, MAX_AUTHOR);
            own.put(&text(&remark.text));
            let initials: String = author
                .split_whitespace()
                .filter_map(|word| word.chars().next())
                .collect();
            own.put(&string(2, &initials, MAX_INITIALS));
            index += 1;
            let mut place = Vec::new();
            place.put_u32(index);
            time(&remark.signature.created)
                .into_iter()
                .for_each(|part| place.put_u16(part));
            place.put_i32(units(x));
            place.put_i32(units(y));
            own.put(&atom(ids::COMMENT_ATOM, 0, &place));
            data.put(&container(ids::COMMENT, 0, &own));
        }
    }
    if data.is_empty() {
        return (data, false);
    }
    let has_replies = slide
        .comments
        .iter()
        .any(|own| !own.thread.replies.is_empty());
    (tagged("___PPT10", &data), has_replies)
}

/// Текст с переводами строк: у обычных строк их не бывает.
fn text(own: &str) -> Vec<u8> {
    let mut data = Vec::new();
    let own = own.replace('\n', "\r");
    let symbols = own
        .chars()
        .filter(|own| *own >= ' ' || matches!(*own, '\r' | '\t'));
    symbols
        .collect::<String>()
        .encode_utf16()
        .take(MAX_TEXT)
        .for_each(|unit| data.put_u16(unit));
    atom(ids::STRING, 1, &data)
}

/// Год, месяц, день недели, день, часы, минуты, секунды и их доли. Без
/// времени все поля нулевые.
fn time(own: &str) -> [u16; 8] {
    let part =
        |from: usize, size: usize| -> Option<u16> { own.get(from..from + size)?.parse().ok() };
    let read = || {
        let (year, month, day) = (part(0, 4)?, part(5, 2)?, part(8, 2)?);
        let clock = |from| part(from, 2).unwrap_or(0);
        let is_date = (1..=12).contains(&month) && (1..=31).contains(&day);
        is_date.then(|| {
            [
                year,
                month,
                weekday(year, month, day),
                day,
                clock(11),
                clock(14),
                clock(17),
                0,
            ]
        })
    };
    read().unwrap_or_default()
}

/// День недели с воскресенья по правилу Сакамото.
fn weekday(year: u16, month: u16, day: u16) -> u16 {
    const SHIFTS: [u32; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
    let shift = SHIFTS[usize::from(month - 1) % 12];
    let year = u32::from(year).max(1) - u32::from(month < 3);
    ((year + year / 4 - year / 100 + year / 400 + shift + u32::from(day)) % 7) as u16
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_gets_its_weekday() {
        // 22 декабря 2026 года — вторник.
        assert_eq!(time("2026-12-22T09:41:07Z"), [2026, 12, 2, 22, 9, 41, 7, 0]);
        assert_eq!(time("вчера"), [0; 8]);
    }
}
