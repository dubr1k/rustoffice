mod clock;
mod hijri;
mod hijri_names;
mod names;

use ro_i18n::Language;

use super::parse::{Calendar, Half, Section, Token, Unit};
use crate::datetime;

/// Показывает дату и время. `None`, если значение вне календаря Excel.
pub(super) fn render(
    section: &Section,
    value: f64,
    shown: f64,
    language: Language,
    date_1904: bool,
    platform: crate::TextPlatform,
) -> Option<String> {
    let clock = clock::Clock::new(section, value, date_1904, platform.russian_mac(language))?;
    let language = section.language().unwrap_or(language);
    let day = clock.day;
    let lunar = section.calendar == Some(Calendar::Hijri);
    let date = if lunar {
        hijri::from_day(day)?
    } else {
        datetime::from_serial(day)?
    };
    let mut names = names::Names::new(section, language, platform, day, date.year)?;
    let whole = clock.seconds % 86_400;
    let (hour, minute, second) = (whole / 3600, whole / 60 % 60, whole % 60);
    let half_day = section
        .tokens
        .iter()
        .any(|token| matches!(token, Token::Half(_)));
    let mut output = String::new();
    // При отдельном разделе для отрицательного числа знак задаёт сама маска.
    if shown < 0.0 {
        output.push('-');
    }
    for token in &section.tokens {
        match token {
            // Повтор единицы, которая уже накоплена в скобках, показывает то же.
            Token::Date(unit, count)
                if section
                    .tokens
                    .iter()
                    .any(|own| matches!(own, Token::Elapsed(known, _) if known == unit)) =>
            {
                output.push_str(&format!("{:0width$}", clock.elapsed(*unit), width = *count));
            }
            Token::Date(unit, count) => {
                let count = *count;
                let padded = |value: u64| {
                    if count >= 2 {
                        format!("{value:02}")
                    } else {
                        value.to_string()
                    }
                };
                match unit {
                    Unit::Year if count <= 2 => output.push_str(&format!("{:02}", date.year % 100)),
                    Unit::Year => output.push_str(&format!("{:04}", date.year)),
                    Unit::BuddhistYear => {
                        let year = date.year + 543;
                        if count <= 2 {
                            output.push_str(&format!("{:02}", year % 100));
                        } else {
                            output.push_str(&format!("{year:04}"));
                        }
                    }
                    // В русском профиле Excel для Mac название эры пусто.
                    Unit::Era => {}
                    Unit::Month if count < 3 => output.push_str(&padded(u64::from(date.month))),
                    Unit::Month => names.month(&mut output, date.month as usize - 1, count),
                    Unit::Day if count < 3 => output.push_str(&padded(u64::from(date.day))),
                    Unit::Day => output.push_str(names.weekday(count)),
                    Unit::Hour => {
                        output.push_str(&padded(if half_day { (hour + 11) % 12 + 1 } else { hour }))
                    }
                    Unit::Minute => output.push_str(&padded(minute)),
                    Unit::Second => output.push_str(&padded(second)),
                }
            }
            Token::Elapsed(unit, count) => {
                output.push_str(&format!("{:0width$}", clock.elapsed(*unit), width = *count));
            }
            Token::Fraction(count) => {
                clock.write_fraction(&mut output, language.pick(',', '.'), *count);
            }
            Token::Half(half) => match half {
                Half::Full => output.push_str(if hour < 12 { "AM" } else { "PM" }),
                Half::Letter(before, after) => {
                    output.push(if hour < 12 { *before } else { *after });
                }
            },
            Token::Literal(text) => output.push_str(text),
            Token::Skip(_) => output.push(' '),
            Token::Slash => output.push('/'),
            Token::Point => output.push('.'),
            Token::Group => output.push(','),
            Token::Digit(symbol) => output.push(*symbol),
            _ => {}
        }
    }
    Some(output)
}
