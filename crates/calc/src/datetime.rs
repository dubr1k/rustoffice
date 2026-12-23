//! Серийные даты Excel в системах 1900 и 1904.

pub(crate) mod mac;

use ro_i18n::Language;

/// Разница между системами дат в днях.
pub const OFFSET_1904: f64 = 1462.0;
/// Последняя дата Excel, 31 декабря 9999 года.
pub const MAX_SERIAL: f64 = 2_958_465.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Date {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 31,
    }
}

/// Число дней от 1 января 1970 года по григорианскому календарю.
fn days_from_civil(year: i32, month: u32, day: u32) -> i64 {
    let year = i64::from(year) - i64::from(month <= 2);
    let era = year.div_euclid(400);
    let year_of_era = year.rem_euclid(400);
    let shifted = i64::from((month + 9) % 12);
    let day_of_year = (153 * shifted + 2) / 5 + i64::from(day) - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    era * 146_097 + day_of_era - 719_468
}

fn civil_from_days(days: i64) -> Date {
    let shifted = days + 719_468;
    let era = shifted.div_euclid(146_097);
    let day_of_era = shifted.rem_euclid(146_097);
    let year_of_era =
        (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let index = (5 * day_of_year + 2) / 153;
    let month = if index < 10 { index + 3 } else { index - 9 } as u32;
    Date {
        year: (year_of_era + era * 400 + i64::from(month <= 2)) as i32,
        month,
        day: (day_of_year - (153 * index + 2) / 5 + 1) as u32,
    }
}

const UNIX_TO_1900: i64 = 25_569;

/// Серийный номер в системе 1900. Несуществующее 29 февраля 1900 года учтено:
/// Excel считает его настоящим ради совместимости с Lotus.
pub fn to_serial(date: Date) -> f64 {
    let days = days_from_civil(date.year, date.month, date.day) + UNIX_TO_1900;
    (if days < 61 { days - 1 } else { days }) as f64
}

pub fn from_serial(serial: f64) -> Option<Date> {
    let days = serial.floor();
    if !(0.0..=MAX_SERIAL).contains(&days) {
        return None;
    }
    let days = days as i64;
    Some(match days {
        0 => Date {
            year: 1900,
            month: 1,
            day: 0,
        },
        60 => Date {
            year: 1900,
            month: 2,
            day: 29,
        },
        1..60 => civil_from_days(days + 1 - UNIX_TO_1900),
        _ => civil_from_days(days - UNIX_TO_1900),
    })
}

/// Складывает год, месяц и день с переносом, как функция DATE.
pub fn compose(year: i64, month: i64, day: i64) -> Option<f64> {
    let months = year * 12 + month - 1;
    let year = i32::try_from(months.div_euclid(12)).ok()?;
    if !(0..=9999).contains(&year) {
        return None;
    }
    let first = to_serial(Date {
        year,
        month: months.rem_euclid(12) as u32 + 1,
        day: 1,
    });
    let serial = first + day as f64 - 1.0;
    (0.0..=MAX_SERIAL).contains(&serial).then_some(serial)
}

/// Сдвигает дату на месяцы, оставляя день в пределах нового месяца.
pub fn add_months(date: Date, months: i64) -> Option<Date> {
    let total = i64::from(date.year) * 12 + i64::from(date.month) - 1 + months;
    let year = i32::try_from(total.div_euclid(12)).ok()?;
    let month = total.rem_euclid(12) as u32 + 1;
    (1900..=9999).contains(&year).then(|| Date {
        year,
        month,
        day: date.day.min(days_in_month(year, month)),
    })
}

/// День недели, где 0 — воскресенье. Следует отсчёту Excel и до марта 1900 года.
pub fn weekday(serial: f64) -> u32 {
    (serial.floor() as i64 + 6).rem_euclid(7) as u32
}

/// Часы, минуты, секунды и доли из дробной части.
pub fn split_time(serial: f64) -> (u32, u32, u32, f64) {
    let seconds = (serial - serial.floor()) * 86_400.0;
    // Погрешность хранения доли суток не должна менять секунду.
    let rounded = (seconds * 1000.0).round() / 1000.0;
    let whole = rounded.floor();
    let total = whole as u32 % 86_400;
    (total / 3600, total / 60 % 60, total % 60, rounded - whole)
}

pub fn month_names(language: Language) -> [&'static str; 12] {
    language.pick(
        [
            "Январь",
            "Февраль",
            "Март",
            "Апрель",
            "Май",
            "Июнь",
            "Июль",
            "Август",
            "Сентябрь",
            "Октябрь",
            "Ноябрь",
            "Декабрь",
        ],
        [
            "January",
            "February",
            "March",
            "April",
            "May",
            "June",
            "July",
            "August",
            "September",
            "October",
            "November",
            "December",
        ],
    )
}

/// Сокращения месяцев, как их показывает формат `МММ`.
pub fn month_short_names(language: Language) -> [&'static str; 12] {
    language.pick(
        [
            "янв", "фев", "мар", "апр", "май", "июн", "июл", "авг", "сен", "окт", "ноя", "дек",
        ],
        [
            "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
        ],
    )
}

pub fn weekday_names(language: Language) -> [&'static str; 7] {
    language.pick(
        [
            "воскресенье",
            "понедельник",
            "вторник",
            "среда",
            "четверг",
            "пятница",
            "суббота",
        ],
        [
            "Sunday",
            "Monday",
            "Tuesday",
            "Wednesday",
            "Thursday",
            "Friday",
            "Saturday",
        ],
    )
}

pub fn weekday_short_names(language: Language) -> [&'static str; 7] {
    language.pick(
        ["Вс", "Пн", "Вт", "Ср", "Чт", "Пт", "Сб"],
        ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"],
    )
}

/// Разбирает дату, время или оба значения из текста.
pub fn parse(text: &str, language: Language) -> Option<f64> {
    parse_in_year(text, language, None)
}

/// Как [`parse`], но дата без года (`5 июл`, `7/5`) относится к году `current`.
pub fn parse_in_year(text: &str, language: Language, current: Option<i32>) -> Option<f64> {
    let parse_date = |text: &str, language| date_in_year(text, language, current);
    if let Some(time) = parse_time(text) {
        return Some(time);
    }
    if let Some(date) = parse_date(text, language) {
        return Some(date);
    }
    // Дата и время разделены пробелом или буквой T стандарта ISO.
    for (at, symbol) in text.char_indices().filter(|(_, c)| *c == ' ' || *c == 'T') {
        let (date, time) = (&text[..at], &text[at + symbol.len_utf8()..]);
        if let (Some(date), Some(time)) = (parse_date(date, language), parse_time(time.trim())) {
            return Some(date + time);
        }
    }
    None
}

pub fn parse_time(text: &str) -> Option<f64> {
    let upper = text.trim().to_uppercase();
    let (body, half) = if let Some(body) = upper.strip_suffix("AM").or(upper.strip_suffix(" A")) {
        (body.trim_end(), Some(0.0))
    } else if let Some(body) = upper.strip_suffix("PM").or(upper.strip_suffix(" P")) {
        (body.trim_end(), Some(12.0))
    } else {
        (upper.as_str(), None)
    };
    let parts: Vec<&str> = body.split(':').collect();
    if parts.len() > 3 || (parts.len() == 1 && half.is_none()) {
        return None;
    }
    let mut values = [0.0f64; 3];
    for (index, part) in parts.iter().enumerate() {
        let fraction = index == 2 || (index == 1 && parts.len() == 2 && part.contains('.'));
        let clean = part.replace(',', ".");
        let valid = !part.is_empty()
            && clean
                .chars()
                .all(|c| c.is_ascii_digit() || (fraction && c == '.'));
        if !valid {
            return None;
        }
        values[index] = clean.parse().ok()?;
    }
    let [mut hours, minutes, seconds] = values;
    if let Some(shift) = half {
        if !(1.0..=12.0).contains(&hours) {
            return None;
        }
        hours = hours % 12.0 + shift;
    }
    if hours > 9999.0 || minutes >= 60.0 || seconds >= 60.0 {
        return None;
    }
    Some((hours * 3600.0 + minutes * 60.0 + seconds) / 86_400.0)
}

fn expand_year(text: &str) -> Option<i32> {
    let year: i32 = text.parse().ok()?;
    match text.len() {
        // Двузначный год: 00–29 относится к 2000-м, 30–99 — к 1900-м.
        1 | 2 => Some(if year < 30 { 2000 + year } else { 1900 + year }),
        4 => Some(year),
        _ => None,
    }
}

fn checked(year: i32, month: u32, day: u32) -> Option<f64> {
    let date = Date { year, month, day };
    // 29.02.1900 существует в календаре Excel.
    if date
        == (Date {
            year: 1900,
            month: 2,
            day: 29,
        })
    {
        return Some(60.0);
    }
    let valid = (1900..=9999).contains(&year)
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day);
    valid.then(|| to_serial(date))
}

pub fn parse_date(text: &str, language: Language) -> Option<f64> {
    date_in_year(text, language, None)
}

fn date_in_year(text: &str, language: Language, current: Option<i32>) -> Option<f64> {
    let text = text.trim().trim_end_matches(['.', ',']);
    let parts: Vec<&str> = text
        .split(['-', '/', '.', ' ', ','])
        .filter(|part| !part.is_empty())
        .collect();
    let numeric = |part: &str| part.bytes().all(|b| b.is_ascii_digit());
    let number = |part: &str| part.parse::<u32>().ok();
    let separator = text
        .chars()
        .find(|c| matches!(c, '-' | '/' | '.' | ' ' | ','))?;
    if parts.iter().all(|part| numeric(part)) {
        if matches!(separator, ' ' | ',') || (separator == '.' && language == Language::English) {
            return None;
        }
        return match parts[..] {
            [year, month, day] if year.len() == 4 => {
                checked(expand_year(year)?, number(month)?, number(day)?)
            }
            [first, second, year] => {
                let (day, month) = match language {
                    Language::Russian => (first, second),
                    Language::English => (second, first),
                };
                checked(expand_year(year)?, number(month)?, number(day)?)
            }
            [first, second] if first.len() <= 2 && second.len() <= 2 => {
                let (day, month) = match language {
                    Language::Russian => (first, second),
                    Language::English => (second, first),
                };
                checked(current?, number(month)?, number(day)?)
            }
            _ => None,
        };
    }
    let month_of = |part: &str| {
        let lower = part.to_lowercase();
        (lower.chars().count() >= 3).then_some(())?;
        [language, Language::English, Language::Russian]
            .into_iter()
            .find_map(|language| {
                let full = month_names(language);
                let short = month_short_names(language);
                (0..12).find(|index| {
                    let name = full[*index].to_lowercase();
                    let genitive = russian_genitive(&name);
                    name == lower || genitive == lower || short[*index].to_lowercase() == lower
                })
            })
            .map(|index| index as u32 + 1)
    };
    match parts[..] {
        [day, month, year] if numeric(day) => {
            checked(expand_year(year)?, month_of(month)?, number(day)?)
        }
        [month, day, year] if numeric(day) && day.len() <= 2 => {
            checked(expand_year(year)?, month_of(month)?, number(day)?)
        }
        [month, year] if numeric(year) && year.len() == 4 => {
            checked(expand_year(year)?, month_of(month)?, 1)
        }
        [day, month] if numeric(day) && day.len() <= 2 => {
            checked(current?, month_of(month)?, number(day)?)
        }
        [month, day] if numeric(day) && day.len() <= 2 => {
            checked(current?, month_of(month)?, number(day)?)
        }
        _ => None,
    }
}

pub fn russian_genitive(name: &str) -> String {
    match name.strip_suffix(['ь', 'й']) {
        Some(stem) => format!("{stem}я"),
        None if name.ends_with('т') => format!("{name}а"),
        None => name.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serials_match_excel() {
        for (year, month, day, serial) in [
            (1900, 1, 1, 1.0),
            (1900, 2, 28, 59.0),
            (1900, 3, 1, 61.0),
            (2008, 1, 1, 39448.0),
            (2026, 12, 19, 46375.0),
            (9999, 12, 31, MAX_SERIAL),
        ] {
            let date = Date { year, month, day };
            assert_eq!(to_serial(date), serial);
            assert_eq!(from_serial(serial), Some(date));
        }
        assert_eq!(from_serial(60.0).unwrap().day, 29);
        assert_eq!(weekday(39448.0), 2, "1 января 2008 года — вторник");
    }

    #[test]
    fn composes_with_carry() {
        assert_eq!(compose(2008, 14, 2), compose(2009, 2, 2));
        assert_eq!(compose(2008, 1, -15), compose(2007, 12, 16));
        assert_eq!(compose(10_000, 1, 1), None);
    }

    #[test]
    fn parses_both_languages() {
        let en = |text: &str| parse(text, Language::English);
        let ru = |text: &str| parse(text, Language::Russian);
        let expected = compose(2011, 8, 22);
        assert_eq!(en("8/22/2011"), expected);
        assert_eq!(ru("22.08.2011"), expected);
        assert_eq!(en("22-Aug-2011"), expected);
        assert_eq!(ru("22 августа 2011"), expected);
        assert_eq!(en("2011/08/22"), expected);
        assert_eq!(en("2011-08-22 12:00"), expected.map(|day| day + 0.5));
        assert_eq!(en("6:30 PM"), Some(18.5 / 24.0));
        assert_eq!(en("2/30/2011"), None);
        assert_eq!(
            en("22.08.2011"),
            None,
            "точка не разделяет даты в английском"
        );
    }
}
