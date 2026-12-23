//! Разбор локального текста в ДАТАЗНАЧ и ЧЗНАЧ на Mac.

use super::{
    OFFSET_1904, checked, date_in_year, expand_year, from_serial, month_names, month_short_names,
    parse_time,
};
use ro_i18n::Language;

/// Возвращает число уже в системе дат книги. Время без даты сохраняет
/// долю суток и не сдвигается на 1462 дня в системе 1904.
pub(crate) fn russian_serial(text: &str, now: f64, date_1904: bool) -> Option<f64> {
    let text = text.trim();
    if let Some(time) = parse_time(text) {
        return Some(time);
    }
    let (date, time) = if text.contains(':') {
        let (date, time) = text.rsplit_once(' ')?;
        (date.trim_end(), parse_time(time)?)
    } else {
        (text, 0.0)
    };
    let year = from_serial(now).map(|d| d.year);
    let date = if date.contains(char::is_alphabetic) {
        named_month(date, year)?
    } else {
        numeric_date(date, year)?
    };
    let start = if date_1904 { OFFSET_1904 } else { 0.0 };
    (date >= start).then_some(date - start + time)
}

fn numeric_date(text: &str, year: Option<i32>) -> Option<f64> {
    let mut parts = text.split(['.', '/', '-']).map(str::trim);
    let first = parts.next()?;
    let second = parts.next()?;
    if first.is_empty() || second.is_empty() || text.contains(',') {
        return None;
    }
    if let Some(third) = parts.next() {
        if third.is_empty() || parts.next().is_some() {
            return None;
        }
    } else if first.len() <= 2 && (second.len() == 4 || second.parse::<u32>().ok()? > 12) {
        // «12.11» — день и месяц текущего года, «12.13» — декабрь 2013.
        return checked(expand_year(second)?, first.parse().ok()?, 1);
    }
    date_in_year(text, Language::Russian, year)
}

/// В русском Excel 16.118 принимаются «июль» и «июл.», включая запись
/// «5июл2011». Название в родительном падеже или на другом языке отклоняется.
fn named_month(text: &str, year: Option<i32>) -> Option<f64> {
    let first = text.find(char::is_alphabetic)?;
    let end = text[first..]
        .find(|c: char| !c.is_alphabetic())
        .map_or(text.len(), |n| first + n);
    let name = text[first..end].to_lowercase();
    let full = month_names(Language::Russian);
    let short = month_short_names(Language::Russian);
    let index = (0..12).find(|&i| {
        name == short[i] || name == full[i].to_lowercase() || (i == 8 && name == "сент")
    })?;
    let month = index as u32 + 1;
    let left = text[..first].trim_end_matches([' ', '.', '-', '/']);
    let right = text[end..].trim_start_matches([' ', '.', '-', '/']);
    match (left, right) {
        ("", y) if y.len() == 4 => checked(expand_year(y)?, month, 1),
        ("", day) | (day, "") if day.len() <= 2 => checked(year?, month, day.parse().ok()?),
        (day, y) if day.len() <= 2 => checked(expand_year(y)?, month, day.parse().ok()?),
        _ => None,
    }
}
