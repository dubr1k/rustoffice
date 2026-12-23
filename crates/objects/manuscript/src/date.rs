//! Даты исправлений и примечаний.

/// Дата из упакованной записи Word (`DTTM`). Пустая строка — даты нет.
pub fn from_packed(packed: u32) -> String {
    let part = |shift: u32, bits: u32| (packed >> shift) & ((1 << bits) - 1);
    let (minute, hour, day, month, year) = (
        part(0, 6),
        part(6, 5),
        part(11, 5),
        part(16, 4),
        part(20, 9) + 1900,
    );
    if packed == 0 || !(1..=31).contains(&day) || !(1..=12).contains(&month) {
        return String::new();
    }
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:00Z")
}

/// Обратная запись. Дата не по ISO 8601 превращается в ноль.
pub fn to_packed(date: &str) -> u32 {
    let part =
        |from: usize, to: usize| date.get(from..to).and_then(|text| text.parse::<u32>().ok());
    let (Some(year), Some(month), Some(day)) = (part(0, 4), part(5, 7), part(8, 10)) else {
        return 0;
    };
    let (hour, minute) = (part(11, 13).unwrap_or(0), part(14, 16).unwrap_or(0));
    let is_known = (1900..2411).contains(&year)
        && (1..=12).contains(&month)
        && (1..=31).contains(&day)
        && hour < 24
        && minute < 60;
    match is_known {
        true => (year - 1900) << 20 | month << 16 | day << 11 | hour << 6 | minute,
        false => 0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_survive_packing() {
        let date = "2026-12-22T09:41:00Z";
        assert_eq!(from_packed(to_packed(date)), date);
        assert_eq!((from_packed(0), to_packed("вчера")), (String::new(), 0));
    }
}
