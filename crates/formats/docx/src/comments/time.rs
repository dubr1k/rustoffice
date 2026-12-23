//! Время примечаний. `w:date` хранит местное время автора, хотя и пишется с
//! `Z`. Время по UTC лежит отдельно и есть только в новых файлах.
//!
//! Модель получает `2026-12-22T13:00:00+03:00`, когда известны оба времени, и
//! `2026-12-22T13:00:00` без пояса, когда известно только местное.

use ro_codecs::Moment;

/// Наибольший сдвиг пояса в минутах.
const FARTHEST: i64 = 14 * 60;

pub(super) fn read(date: &str, utc: Option<&str>) -> String {
    let local = date.trim().trim_end_matches('Z');
    let parsed = Moment::parse(local).zip(utc.and_then(Moment::parse));
    let shift = parsed.map(|(local, utc)| (local, local.0 - utc.0));
    match shift {
        Some((local, seconds)) if seconds % 60 == 0 && (seconds / 60).abs() <= FARTHEST => {
            let minutes = seconds / 60;
            let zone = match minutes {
                0 => "Z".to_owned(),
                _ => {
                    let sign = if minutes < 0 { '-' } else { '+' };
                    let (hours, rest) = (minutes.abs() / 60, minutes.abs() % 60);
                    format!("{sign}{hours:02}:{rest:02}")
                }
            };
            format!("{}{zone}", &local.to_iso()[..19])
        }
        _ => local.to_owned(),
    }
}

/// Местное время для `w:date` и время по UTC, если пояс известен.
pub(super) fn write(created: &str) -> (Option<String>, Option<String>) {
    let created = created.trim();
    let zone = created
        .find('T')
        .and_then(|time| Some(time + created[time..].find(['Z', '+', '-'])?));
    let local = &created[..zone.unwrap_or(created.len())];
    if Moment::parse(local).is_none() {
        return (None, None);
    }
    let utc = zone.and_then(|_| Moment::parse(created));
    let utc = utc.map(|utc| format!("{}Z", &utc.to_iso()[..19]));
    (Some(format!("{local}Z")), utc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_zone_survives_a_round_trip() {
        for created in [
            "2026-12-22T01:30:00+03:00",
            "2026-12-22T23:30:00-05:30",
            "2026-12-22T10:00:00Z",
            "2026-12-22T10:00:00",
        ] {
            let (date, utc) = write(created);
            assert_eq!(read(&date.unwrap(), utc.as_deref()), created);
        }
        let (_, utc) = write("2026-12-22T01:30:00+03:00");
        assert_eq!(utc.as_deref(), Some("2026-12-21T22:30:00Z"));
        assert_eq!(write(""), (None, None));
    }
}
