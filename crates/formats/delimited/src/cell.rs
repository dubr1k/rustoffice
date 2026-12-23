//! Какое значение записано в поле.

use ro_calc::{Value, coerce, datetime};
use ro_i18n::Language;

/// Правила чтения всего файла.
#[derive(Debug, Clone, Copy)]
pub struct Reading {
    pub language: Language,
    /// Запятая разделяет поля, поэтому в числе она означает тысячи.
    pub has_commas: bool,
    pub is_text: bool,
}

/// Значение и числовой формат, с которым оно выглядит как в файле.
pub(crate) type Entry = (Value, Option<String>);

/// В числе Excel хранит пятнадцать значащих цифр. Остальные потерялись бы.
const PRECISION: usize = 15;

impl Reading {
    /// `None` — ячейка пустая.
    pub(crate) fn entry(self, text: &str) -> Option<Entry> {
        if text.is_empty() {
            return None;
        }
        let known = (!self.is_text)
            .then(|| {
                self.number(text)
                    .or_else(|| moment(text))
                    .or_else(|| self.flag(text))
            })
            .flatten();
        Some(known.unwrap_or_else(|| (Value::text(text), None)))
    }

    fn flag(self, text: &str) -> Option<Entry> {
        let flag = coerce::parse_bool(text, self.language)?;
        let shown = coerce::to_text(&Value::Bool(flag), self.language).ok()?;
        (*shown == *text).then_some((Value::Bool(flag), None))
    }

    fn number(self, text: &str) -> Option<Entry> {
        let digits = text.strip_prefix('-').unwrap_or(text);
        if let Some(space) = SPACES.into_iter().find(|space| digits.contains(*space)) {
            // Запятая после пробелов — всегда дробная часть, если не делит поля.
            let point = match self.has_commas {
                false if digits.contains(',') => ',',
                _ => '.',
            };
            return grouped(text, digits, (space, point));
        }
        if self.has_commas && digits.contains(',') {
            return grouped(text, digits, (',', '.'));
        }
        let (whole, decimals) = match digits.split_once(['.', ',']) {
            Some((whole, decimals)) => (whole, Some(decimals)),
            None => (digits, None),
        };
        let is_plain = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
        let has_zeros = whole.len() > 1 && whole.starts_with('0');
        if !is_plain(whole) || has_zeros || !decimals.is_none_or(is_plain) {
            return None;
        }
        let count = decimals.map_or(0, str::len);
        if whole.len() + count > PRECISION {
            return None;
        }
        let number: f64 = text.replace(',', ".").parse().ok()?;
        // «-0» показалось бы как «0».
        if number == 0.0 && text.starts_with('-') {
            return None;
        }
        let is_even = decimals.is_some_and(|decimals| decimals.ends_with('0'));
        let format = is_even.then(|| format!("0.{}", "0".repeat(count)));
        Some((Value::Number(number), format))
    }
}

/// Пробелы между тысячами: обычный, неразрывный и узкий неразрывный.
const SPACES: [char; 3] = [' ', '\u{A0}', '\u{202F}'];

/// Число с разделителем тысяч: `1,234,567.50` или `1 234 567,50`.
fn grouped(text: &str, digits: &str, (thousands, point): (char, char)) -> Option<Entry> {
    let (whole, decimals) = digits.split_once(point).unwrap_or((digits, ""));
    let mut groups = whole.split(thousands);
    let first = groups.next()?;
    let is_plain = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
    let is_right = (1..=3).contains(&first.len())
        && !first.starts_with('0')
        && is_plain(first)
        && groups.all(|group| group.len() == 3 && is_plain(group))
        && is_plain(decimals)
        && !digits.ends_with(point);
    if !is_right || digits.chars().count() > PRECISION {
        return None;
    }
    let plain = text.replace(thousands, "").replace(point, ".");
    let number: f64 = plain.parse().ok()?;
    let format = match decimals.len() {
        0 => "#,##0".to_owned(),
        count => format!("#,##0.{}", "0".repeat(count)),
    };
    Some((Value::Number(number), Some(format)))
}

/// Дата `2026-12-22` или `22.12.2026`, время и то и другое вместе.
fn moment(text: &str) -> Option<Entry> {
    if let Some((serial, format)) = time(text) {
        return Some((Value::Number(serial), Some(format.into())));
    }
    let (day, rest) = text.split_at_checked(10)?;
    let (serial, date) = date(day)?;
    if rest.is_empty() {
        return Some((Value::Number(serial), Some(date.into())));
    }
    let (part, format) = time(rest.strip_prefix(' ')?)?;
    Some((
        Value::Number(serial + part),
        Some(format!("{date} {format}")),
    ))
}

fn fixed(text: &str, length: usize) -> Option<i64> {
    let is_right = text.len() == length && text.bytes().all(|byte| byte.is_ascii_digit());
    is_right.then(|| text.parse().ok()).flatten()
}

fn date(text: &str) -> Option<(f64, &'static str)> {
    let mut parts = text.split(['-', '.']);
    let (a, b, c) = (parts.next()?, parts.next()?, parts.next()?);
    let (year, month, day, format) = match text.as_bytes() {
        [_, _, _, _, b'-', _, _, b'-', _, _] => (a, b, c, "yyyy-mm-dd"),
        [_, _, b'.', _, _, b'.', _, _, _, _] => (c, b, a, "dd.mm.yyyy"),
        _ => return None,
    };
    let (year, month, day) = (fixed(year, 4)?, fixed(month, 2)?, fixed(day, 2)?);
    let serial = datetime::compose(year, month, day)?;
    // Дата 31 февраля сдвинулась бы на март.
    let known = datetime::from_serial(serial)?;
    let same = (
        i64::from(known.year),
        i64::from(known.month),
        i64::from(known.day),
    );
    (year >= 1900 && same == (year, month, day)).then_some((serial, format))
}

fn time(text: &str) -> Option<(f64, &'static str)> {
    let mut parts = text.split(':');
    let hour = fixed(parts.next()?, 2).filter(|hour| *hour < 24)?;
    let minute = fixed(parts.next()?, 2).filter(|minute| *minute < 60)?;
    let second = match parts.next() {
        Some(second) => Some(fixed(second, 2).filter(|second| *second < 60)?),
        None => None,
    };
    if parts.next().is_some() {
        return None;
    }
    let seconds = hour * 3600 + minute * 60 + second.unwrap_or(0);
    let format = match second {
        Some(_) => "hh:mm:ss",
        None => "hh:mm",
    };
    Some((seconds as f64 / 86_400.0, format))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str, has_commas: bool) -> Entry {
        let rules = Reading {
            language: Language::Russian,
            has_commas,
            is_text: false,
        };
        rules.entry(text).unwrap()
    }

    #[test]
    fn numbers_keep_their_look() {
        let number = |value: f64, format: &str| {
            let format = (!format.is_empty()).then(|| format.to_owned());
            (Value::Number(value), format)
        };
        assert_eq!(read("1250", false), number(1250.0, ""));
        assert_eq!(read("-2,5", false), number(-2.5, ""));
        assert_eq!(read("1.50", true), number(1.5, "0.00"));
        assert_eq!(read("1,234.50", true), number(1234.5, "#,##0.00"));
        assert_eq!(read("1 234,50", false), number(1234.5, "#,##0.00"));
        assert_eq!(
            read("-12\u{A0}345\u{A0}678", false),
            number(-12_345_678.0, "#,##0")
        );
        assert_eq!(read("1\u{202F}234.5", true), number(1234.5, "#,##0.0"));
        assert_eq!(read("2026-12-22", true).1.unwrap(), "yyyy-mm-dd");
        assert_eq!(
            read("22.12.2026 09:30", true).1.unwrap(),
            "dd.mm.yyyy hh:mm"
        );
        assert_eq!(read("ИСТИНА", true).0, Value::Bool(true));
    }

    #[test]
    fn codes_stay_text() {
        let codes = [
            "007",
            "+79161234567",
            "1234567890123456",
            "1E5",
            "-0",
            "=A1+1",
            "31.02.2026",
            "1.2.3",
            "TRUE",
            " 5",
            "1,23",
            "1 23",
            "12 34 56",
            "0 123",
            "1 234 ",
            "1 234\u{A0}567",
        ];
        for code in codes {
            assert_eq!(read(code, true), (Value::text(code), None), "{code}");
        }
    }
}
