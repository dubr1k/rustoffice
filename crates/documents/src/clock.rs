//! Текущее время: в счёте электронных таблиц и для подписей в документах.

use std::time::{SystemTime, UNIX_EPOCH};

use ro_codecs::Moment;

/// Дней от начала системы 1900 до 1 января 1970 года.
const UNIX_START: f64 = 25_569.0;

/// Дата и время для TODAY и NOW. `offset_minutes` — сдвиг местного времени
/// от UTC: стандартная библиотека его не сообщает.
pub fn spreadsheet_now(offset_minutes: i32) -> f64 {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    UNIX_START + elapsed.as_secs_f64() / 86_400.0 + f64::from(offset_minutes) / 1440.0
}

/// Текущее время по UTC.
pub fn now() -> Moment {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    Moment(i64::try_from(elapsed.as_secs()).unwrap_or(0))
}

/// Время по UTC для подписи примечания.
pub fn utc_stamp() -> String {
    now().to_iso()
}

/// Местное время с поясом: `2026-12-22T13:00:00+03:00`. Word хранит в
/// документе именно местное время автора.
pub fn zoned_stamp(offset_minutes: i32) -> String {
    let local = now().shift(i64::from(offset_minutes)).to_iso();
    let zone = match offset_minutes {
        0 => "Z".to_owned(),
        shift => {
            let sign = if shift < 0 { '-' } else { '+' };
            let shift = shift.unsigned_abs();
            format!("{sign}{:02}:{:02}", shift / 60, shift % 60)
        }
    };
    format!("{}{zone}", &local[..19])
}

/// Подпись с поясом — в местном времени читателя. Без пояса известно только
/// местное время автора, его и видно.
pub fn zoned_time(stamp: &str, offset_minutes: i32) -> String {
    let time = stamp.split_once('T').map_or("", |(_, time)| time);
    match time.contains(['Z', '+', '-']) {
        true => local_time(stamp, offset_minutes),
        false => local_time(stamp, 0),
    }
}

/// Местное время события, которое записано секундами с начала 1970 года.
pub fn local_seconds(seconds: u64, offset_minutes: i32) -> String {
    let moment = Moment(i64::try_from(seconds).unwrap_or(0));
    moment.shift(i64::from(offset_minutes)).to_short()
}

/// Подпись из файла в местном времени. Непонятная запись остаётся как есть.
pub fn local_time(stamp: &str, offset_minutes: i32) -> String {
    match Moment::parse(stamp) {
        Some(moment) => moment.shift(i64::from(offset_minutes)).to_short(),
        None => stamp.to_owned(),
    }
}
