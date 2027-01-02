//! Чтение и запись дат и времени по шаблонам .NET и правилам региона.

use crate::culture::{Culture, DateOrder};
use crate::moment::{
    self, TICKS_PER_DAY, TICKS_PER_HOUR, TICKS_PER_MINUTE, TICKS_PER_SECOND, civil, day_number,
};

/// Что удалось прочитать: день, время от полуночи, смещение в минутах.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(super) struct Moment {
    pub day: Option<i32>,
    pub time: Option<i64>,
    pub offset: Option<i32>,
}

/// Двузначный год: до 49 — XXI век, как в .NET.
fn full_year(number: i64, length: usize) -> Option<i32> {
    let year = i32::try_from(number).ok()?;
    Some(match length {
        1 | 2 if year <= 49 => 2000 + year,
        1 | 2 => 1900 + year,
        _ => year,
    })
}

fn month_by_name(word: &str, culture: &Culture) -> Option<u32> {
    let lower = word.to_lowercase();
    if lower == "мая" {
        return Some(5);
    }
    let start = |text: &str| text.chars().take(3).collect::<String>();
    if lower.chars().count() < 3 {
        return None;
    }
    let english = Culture::find("en-US").ok()?;
    [culture, english].into_iter().find_map(|culture| {
        culture
            .months()
            .position(|name| start(&name.to_lowercase()) == start(&lower))
            .map(|at| at as u32 + 1)
    })
}

#[derive(Debug, Clone, PartialEq)]
enum Part {
    Number(i64, usize),
    Word(String),
    Sign(char),
}

fn parts(text: &str) -> Option<Vec<Part>> {
    let mut output = Vec::new();
    let mut letters = text.chars().peekable();
    while let Some(letter) = letters.next() {
        if letter.is_ascii_digit() {
            let mut digits = letter.to_string();
            while let Some(next) = letters.next_if(char::is_ascii_digit) {
                digits.push(next);
            }
            output.push(Part::Number(digits.parse().ok()?, digits.len()));
        } else if letter.is_alphabetic() {
            let mut word = letter.to_string();
            while let Some(next) = letters.next_if(|next| next.is_alphabetic() || *next == '\'') {
                word.push(next);
            }
            output.push(Part::Word(word));
        } else if letter.is_whitespace() {
            output.push(Part::Sign(' '));
        } else {
            output.push(Part::Sign(letter));
        }
    }
    Some(output)
}

/// Свободная запись: ISO 8601, порядок региона, названия месяцев.
pub(super) fn parse(text: &str, culture: &Culture) -> Option<Moment> {
    let parts = parts(text.trim())?;
    if parts.is_empty() {
        return None;
    }
    let clock = parts
        .windows(2)
        .position(|pair| matches!(pair, [Part::Number(..), Part::Sign(':')]));
    let (date, time) = match clock {
        Some(at) => parts.split_at(at),
        None => (&parts[..], &[][..]),
    };
    let mut output = Moment::default();
    if !time.is_empty() {
        let (ticks, offset) = clock_time(time)?;
        output.time = Some(ticks);
        output.offset = offset;
    }
    let date: Vec<_> = date
        .iter()
        .filter(|part| !matches!(part, Part::Word(word) if word == "T"))
        .cloned()
        .collect();
    if date.iter().any(|part| !matches!(part, Part::Sign(_))) {
        output.day = Some(calendar_day(&date, culture)?);
    } else if clock.is_none() {
        return None;
    }
    Some(output)
}

fn clock_time(parts: &[Part]) -> Option<(i64, Option<i32>)> {
    let mut at = 0;
    let number = |at: usize| match parts.get(at) {
        Some(Part::Number(value, length)) => Some((*value, *length)),
        _ => None,
    };
    let is_sign = |at: usize, sign: char| parts.get(at) == Some(&Part::Sign(sign));
    let (mut hour, _) = number(at)?;
    at += 2;
    let (minute, _) = number(at)?;
    at += 1;
    let (mut second, mut fraction) = (0, 0);
    if is_sign(at, ':') {
        second = number(at + 1)?.0;
        at += 2;
        if is_sign(at, '.') || is_sign(at, ',') {
            let (value, length) = number(at + 1)?;
            if length > 9 {
                return None;
            }
            fraction =
                (value as f64 / 10f64.powi(length as i32) * TICKS_PER_SECOND as f64).round() as i64;
            at += 2;
        }
    }
    let mut offset = None;
    while at < parts.len() {
        match &parts[at] {
            Part::Sign(' ') => at += 1,
            Part::Word(word) if offset.is_none() => {
                match word.to_lowercase().as_str() {
                    "z" => offset = Some(0),
                    "am" if (1..=12).contains(&hour) => hour %= 12,
                    "pm" if (1..=12).contains(&hour) => hour = hour % 12 + 12,
                    _ => return None,
                }
                at += 1;
            }
            Part::Sign(sign @ ('+' | '-')) => {
                let (hours, length) = number(at + 1)?;
                let (hours, minutes) = if length == 4 {
                    at += 2;
                    (hours / 100, hours % 100)
                } else if is_sign(at + 2, ':') {
                    let minutes = number(at + 3)?.0;
                    at += 4;
                    (hours, minutes)
                } else {
                    at += 2;
                    (hours, 0)
                };
                if hours > 14 || minutes > 59 {
                    return None;
                }
                let total = (hours * 60 + minutes) as i32;
                offset = Some(if *sign == '-' { -total } else { total });
            }
            _ => return None,
        }
    }
    let is_valid = hour < 24 && minute < 60 && second < 60;
    is_valid.then(|| {
        let ticks = hour * TICKS_PER_HOUR
            + minute * TICKS_PER_MINUTE
            + second * TICKS_PER_SECOND
            + fraction;
        (ticks.min(TICKS_PER_DAY - 1), offset)
    })
}

fn calendar_day(parts: &[Part], culture: &Culture) -> Option<i32> {
    let allowed = |sign: char| matches!(sign, '.' | '/' | '-' | ' ' | ',');
    let mut numbers = Vec::new();
    let mut month = None;
    for part in parts {
        match part {
            Part::Number(value, length) => numbers.push((*value, *length)),
            Part::Word(word) => {
                let lower = word.to_lowercase();
                if let Some(found) = month_by_name(word, culture) {
                    if month.replace(found).is_some() {
                        return None;
                    }
                    continue;
                }
                let is_day = (0..7).any(|day| culture.day(day).to_lowercase().starts_with(&lower));
                // «г.» и «года» после года допустимы.
                if !is_day && !matches!(lower.as_str(), "г" | "года" | "de" | "th" | "st" | "nd")
                {
                    return None;
                }
            }
            Part::Sign(sign) if allowed(*sign) => {}
            Part::Sign(_) => return None,
        }
    }
    if let Some(month) = month {
        return match numbers[..] {
            [(year, 4)] => day_number(year as i32, month, 1),
            [(day, 1 | 2), (year, length)] => {
                day_number(full_year(year, length)?, month, u32::try_from(day).ok()?)
            }
            [(year, 4), (day, 1 | 2)] => day_number(year as i32, month, u32::try_from(day).ok()?),
            _ => None,
        };
    }
    let small = |value: i64| u32::try_from(value).ok();
    match numbers[..] {
        // 20270102
        [(value, 8)] => day_number(
            (value / 10_000) as i32,
            small(value / 100 % 100)?,
            small(value % 100)?,
        ),
        [(year, 4), (month, _), (day, _)] => day_number(year as i32, small(month)?, small(day)?),
        [(first, 1 | 2), (second, 1 | 2), (year, length)] if length <= 4 => {
            let year = full_year(year, length)?;
            match culture.order {
                DateOrder::Mdy => day_number(year, small(first)?, small(second)?),
                _ => day_number(year, small(second)?, small(first)?),
            }
        }
        [(year, 4), (month, 1 | 2)] => day_number(year as i32, small(month)?, 1),
        [(month, 1 | 2), (year, 4)] => day_number(year as i32, small(month)?, 1),
        _ => None,
    }
}

enum Mark {
    /// Буква шаблона и сколько раз она повторена.
    Field(char, usize),
    Text(char),
}

fn marks(pattern: &str) -> Vec<Mark> {
    let mut output = Vec::new();
    let mut letters = pattern.chars().peekable();
    while let Some(letter) = letters.next() {
        match letter {
            'd' | 'M' | 'y' | 'h' | 'H' | 'm' | 's' | 'f' | 'F' | 't' | 'z' | 'K' => {
                let mut count = 1;
                while letters.next_if_eq(&letter).is_some() {
                    count += 1;
                }
                output.push(Mark::Field(letter, count));
            }
            '\'' | '"' => {
                for inner in letters.by_ref().take_while(|own| *own != letter) {
                    output.push(Mark::Text(inner));
                }
            }
            '\\' => output.extend(letters.next().map(Mark::Text)),
            '%' => {}
            _ => output.push(Mark::Text(letter)),
        }
    }
    output
}

/// Однобуквенный шаблон .NET.
fn standard(pattern: &str, culture: &Culture) -> Option<String> {
    let long_date = match culture.tag {
        "en-US" => "dddd, MMMM d, yyyy",
        "ru-RU" => "d MMMM yyyy 'г.'",
        "de-DE" => "dddd, d. MMMM yyyy",
        _ => "d MMMM yyyy",
    };
    let (date, short, long) = (
        culture.short_date(),
        culture.short_time(),
        culture.long_time(),
    );
    Some(match pattern {
        "d" => date,
        "D" => long_date.to_owned(),
        "t" => short.to_owned(),
        "T" => long.to_owned(),
        "g" => format!("{date} {short}"),
        "G" => format!("{date} {long}"),
        "f" => format!("{long_date} {short}"),
        "F" => format!("{long_date} {long}"),
        "s" => "yyyy-MM-dd'T'HH:mm:ss".to_owned(),
        "u" => "yyyy-MM-dd HH:mm:ss'Z'".to_owned(),
        "o" | "O" => "yyyy-MM-dd'T'HH:mm:ss.fffffffK".to_owned(),
        "M" | "m" if culture.tag == "en-US" => "MMMM d".to_owned(),
        "M" | "m" => "d MMMM".to_owned(),
        "Y" | "y" => "MMMM yyyy".to_owned(),
        _ => return None,
    })
}

/// Месяц рядом с числом: «2 января».
fn genitive(name: &str, culture: &Culture) -> String {
    let change = |ending: &str, other: &str| {
        name.strip_suffix(ending)
            .map(|stem| format!("{stem}{other}"))
    };
    match culture.tag {
        "ru-RU" => change("ь", "я")
            .or_else(|| change("й", "я"))
            .unwrap_or_else(|| format!("{name}а")),
        "uk-UA" => change("ень", "ня")
            .or_else(|| change("ий", "ого"))
            .unwrap_or_else(|| format!("{name}а")),
        _ => name.to_owned(),
    }
}

pub(super) fn format(value: Moment, pattern: &str, culture: &Culture) -> Option<String> {
    let full = if pattern.chars().count() == 1 {
        standard(pattern, culture)?
    } else {
        pattern.to_owned()
    };
    let is_iso = matches!(pattern, "s" | "u" | "o" | "O");
    let marks = marks(&full);
    let has_day = marks
        .iter()
        .any(|mark| matches!(mark, Mark::Field('d', 1 | 2)));
    let day = value.day.unwrap_or(0);
    let (year, month, date) = civil(day);
    let time = value.time.unwrap_or(0);
    let (hour, minute, second, ticks) = moment::split_time(time);
    let mut output = String::new();
    for mark in &marks {
        let (letter, count) = match mark {
            Mark::Text('/') if !is_iso => {
                output.push(culture.date_sign);
                continue;
            }
            Mark::Text(letter) => {
                output.push(*letter);
                continue;
            }
            Mark::Field(letter, count) => (*letter, *count),
        };
        let needs_day = matches!(letter, 'd' | 'M' | 'y');
        let needs_time = matches!(letter, 'h' | 'H' | 'm' | 's' | 'f' | 'F' | 't');
        if (needs_day && value.day.is_none())
            || (needs_time && value.time.is_none() && value.day.is_none())
        {
            return None;
        }
        let padded = |number: u32| {
            if count == 1 {
                number.to_string()
            } else {
                format!("{number:02}")
            }
        };
        let half = if hour % 12 == 0 { 12 } else { hour % 12 };
        output.push_str(&match (letter, count) {
            ('d', 1 | 2) => padded(date),
            ('d', 3) => culture.short_day(moment::weekday(day)),
            ('d', _) => culture.day(moment::weekday(day)).to_owned(),
            ('M', 1 | 2) => padded(month),
            ('M', 3) => culture.short_month(month),
            ('M', _) if has_day => genitive(culture.month(month), culture),
            ('M', _) => culture.month(month).to_owned(),
            ('y', 1) => (year % 100).to_string(),
            ('y', 2) => format!("{:02}", year % 100),
            ('y', _) => format!("{year:0count$}"),
            ('h', _) => padded(half),
            ('H', _) => padded(hour),
            ('m', _) => padded(minute),
            ('s', _) => padded(second),
            ('f' | 'F', _) => {
                let digits = format!("{ticks:07}");
                let digits = &digits[..count.min(7)];
                if letter == 'F' {
                    digits.trim_end_matches('0').to_owned()
                } else {
                    digits.to_owned()
                }
            }
            ('t', _) => {
                let name = if hour < 12 { "AM" } else { "PM" };
                name[..count.min(2)].to_owned()
            }
            ('z' | 'K', _) => match value.offset {
                None => String::new(),
                Some(0) if letter == 'K' && is_iso => "+00:00".to_owned(),
                Some(offset) => {
                    let sign = if offset < 0 { '-' } else { '+' };
                    let (hours, minutes) = (offset.abs() / 60, offset.abs() % 60);
                    match (letter, count) {
                        ('z', 1) => format!("{sign}{hours}"),
                        ('z', 2) => format!("{sign}{hours:02}"),
                        _ => format!("{sign}{hours:02}:{minutes:02}"),
                    }
                }
            },
            _ => String::new(),
        });
    }
    Some(output)
}

/// Чтение строго по шаблону.
pub(super) fn parse_exact(text: &str, pattern: &str, culture: &Culture) -> Option<Moment> {
    let full = if pattern.chars().count() == 1 {
        standard(pattern, culture)?
    } else {
        pattern.to_owned()
    };
    let (mut year, mut month, mut day) = (None, None, None);
    let (mut hour, mut minute, mut second, mut fraction) = (None, 0, 0, 0);
    let mut is_afternoon = None;
    let mut offset = None;
    let mut rest = text.trim();
    let digits = |rest: &mut &str, most: usize| -> Option<i64> {
        let length = rest
            .bytes()
            .take(most)
            .take_while(u8::is_ascii_digit)
            .count();
        let value = rest[..length].parse().ok();
        *rest = &rest[length..];
        value
    };
    for mark in marks(&full) {
        match mark {
            Mark::Text(sign) => {
                let sign = if sign == '/' { culture.date_sign } else { sign };
                rest = rest
                    .strip_prefix(sign)
                    .or_else(|| rest.strip_prefix('/').filter(|_| sign == culture.date_sign))?;
            }
            Mark::Field(letter, count) => {
                let wide = if count == 1 { 2 } else { count };
                match (letter, count) {
                    ('d', 1 | 2) => day = Some(digits(&mut rest, 2)?),
                    ('d', _) => rest = rest.trim_start_matches(char::is_alphabetic),
                    ('M', 1 | 2) => month = Some(digits(&mut rest, 2)?),
                    ('M', _) => {
                        let length = rest
                            .find(|letter: char| !letter.is_alphabetic())
                            .unwrap_or(rest.len());
                        month = Some(i64::from(month_by_name(&rest[..length], culture)?));
                        rest = &rest[length..];
                    }
                    ('y', _) => {
                        let value = digits(&mut rest, wide.max(2))?;
                        year = Some(full_year(value, count.max(2))?);
                    }
                    ('h' | 'H', _) => hour = Some(digits(&mut rest, 2)?),
                    ('m', _) => minute = digits(&mut rest, 2)?,
                    ('s', _) => second = digits(&mut rest, 2)?,
                    ('f' | 'F', _) => {
                        let before = rest.len();
                        let value = digits(&mut rest, count)?;
                        let length = (before - rest.len()) as i32;
                        fraction = (value as f64 * 10f64.powi(7 - length)) as i64;
                    }
                    ('t', _) => {
                        let mark = rest.get(..count.min(2))?.to_uppercase();
                        is_afternoon = Some(mark.starts_with('P'));
                        rest = &rest[mark.len()..];
                    }
                    _ => {
                        if let Some(tail) = rest.strip_prefix('Z') {
                            offset = Some(0);
                            rest = tail;
                        } else {
                            let sign = if rest.starts_with('-') { -1 } else { 1 };
                            rest = rest.strip_prefix(['+', '-'])?;
                            let hours = digits(&mut rest, 2)?;
                            rest = rest.strip_prefix(':').unwrap_or(rest);
                            let minutes = digits(&mut rest, 2).unwrap_or(0);
                            offset = Some(sign * (hours * 60 + minutes) as i32);
                        }
                    }
                }
            }
        }
    }
    if !rest.is_empty() {
        return None;
    }
    let mut output = Moment {
        offset,
        ..Moment::default()
    };
    if year.is_some() || month.is_some() || day.is_some() {
        output.day = Some(day_number(
            year?,
            u32::try_from(month.unwrap_or(1)).ok()?,
            u32::try_from(day.unwrap_or(1)).ok()?,
        )?);
    }
    if let Some(mut hour) = hour {
        if let Some(is_afternoon) = is_afternoon {
            hour = hour % 12 + if is_afternoon { 12 } else { 0 };
        }
        if hour > 23 || minute > 59 || second > 59 {
            return None;
        }
        output.time = Some(
            hour * TICKS_PER_HOUR
                + minute * TICKS_PER_MINUTE
                + second * TICKS_PER_SECOND
                + fraction,
        );
    }
    Some(output)
}

/// Промежуток: `1.02:03:04.5`, `02:03`, `-1.00:00:00`.
pub(super) fn parse_duration(text: &str) -> Option<i64> {
    let text = text.trim();
    let (text, sign) = match text.strip_prefix('-') {
        Some(rest) => (rest, -1),
        None => (text, 1),
    };
    if let Ok(days) = text.parse::<i64>() {
        return days.checked_mul(sign * TICKS_PER_DAY);
    }
    let mut fields = text.split(':');
    let first = fields.next()?;
    let (days, hours) = match first.split_once('.') {
        Some((days, hours)) => (days.parse::<i64>().ok()?, hours),
        None => (0, first),
    };
    let hours: i64 = hours.parse().ok()?;
    let minutes: i64 = fields.next()?.parse().ok()?;
    let seconds: f64 = match fields.next() {
        Some(text) => text.parse().ok()?,
        None => 0.0,
    };
    if fields.next().is_some() || hours > 23 || minutes > 59 || !(0.0..60.0).contains(&seconds) {
        return None;
    }
    Some(
        sign * (days.checked_mul(TICKS_PER_DAY)?
            + hours * TICKS_PER_HOUR
            + minutes * TICKS_PER_MINUTE
            + moment::seconds(seconds)),
    )
}

pub(super) fn duration_text(ticks: i64) -> String {
    let sign = if ticks < 0 { "-" } else { "" };
    let size = ticks.abs();
    let (hour, minute, second, rest) = moment::split_time(size);
    let mut output = sign.to_owned();
    let days = size / TICKS_PER_DAY;
    if days > 0 {
        output.push_str(&format!("{days}."));
    }
    output.push_str(&format!("{hour:02}:{minute:02}:{second:02}"));
    if rest > 0 {
        output.push_str(&format!(".{rest:07}"));
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn day(year: i32, month: u32, date: u32) -> Option<i32> {
        day_number(year, month, date)
    }

    #[test]
    fn dates_follow_the_culture() {
        for (text, tag, expected) in [
            ("2027-01-02", "ru-RU", day(2027, 1, 2)),
            ("02.01.2027", "ru-RU", day(2027, 1, 2)),
            ("1/2/2027", "en-US", day(2027, 1, 2)),
            ("1/2/2027", "en-GB", day(2027, 2, 1)),
            ("2 января 2027 г.", "ru-RU", day(2027, 1, 2)),
            ("5 мая 27", "ru-RU", day(2027, 5, 5)),
            ("Jan 2, 2027", "en-US", day(2027, 1, 2)),
            ("March 2026", "en-US", day(2026, 3, 1)),
            ("20270102", "en-US", day(2027, 1, 2)),
            ("31.02.2027", "ru-RU", None),
            ("13/13/2027", "en-US", None),
            ("привет", "ru-RU", None),
        ] {
            let culture = Culture::find(tag).expect("регион");
            let found = parse(text, culture).and_then(|own| own.day);
            assert_eq!(found, expected, "{text} {tag}");
        }
    }

    #[test]
    fn moments_keep_time_and_zone() {
        let culture = Culture::find("en-US").expect("регион");
        let found = parse("2027-01-02T03:04:05.25+03:00", culture).expect("момент");
        assert_eq!(found.offset, Some(180));
        assert_eq!(
            format(found, "yyyy-MM-dd HH:mm:ss.ff zzz", culture).as_deref(),
            Some("2027-01-02 03:04:05.25 +03:00")
        );
        let evening = parse("1/2/2027 9:05 PM", culture).expect("вечер");
        assert_eq!(
            format(evening, "dd.MM.yy H:mm", culture).as_deref(),
            Some("02.01.27 21:05")
        );
        let exact = parse_exact("02-Jan-2027", "dd-MMM-yyyy", culture);
        assert_eq!(exact.and_then(|own| own.day), day(2027, 1, 2));
        assert_eq!(parse_duration("1.02:03:04"), Some(937_840_000_000));
        assert_eq!(duration_text(937_840_000_000), "1.02:03:04");
    }

    #[test]
    fn russian_months_are_declined() {
        let culture = Culture::find("ru-RU").expect("регион");
        let value = Moment {
            day: day(2027, 3, 8),
            ..Moment::default()
        };
        assert_eq!(
            format(value, "d MMMM yyyy", culture).as_deref(),
            Some("8 марта 2027")
        );
        assert_eq!(
            format(value, "MMMM yyyy", culture).as_deref(),
            Some("март 2027")
        );
    }
}
