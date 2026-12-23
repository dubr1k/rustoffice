//! Приведение значений к типам.

use super::{CENTS, Kind, Object, Text, Value, date};
use crate::fault::Fault;
use crate::locale::Locale;

/// Округление к ближайшему чётному, как у `CInt` и `CLng`.
fn rounded(value: f64) -> f64 {
    value.round_ties_even()
}

impl Value {
    /// Значение как число. Дата и логическое тоже числа, текст читается по
    /// американским правилам: язык знает [`Value::number_in`].
    pub fn number(&self) -> Result<f64, Fault> {
        Ok(match self {
            Self::Empty => 0.0,
            Self::Boolean(own) => -f64::from(u8::from(*own)),
            Self::Byte(own) => f64::from(*own),
            Self::Integer(own) => f64::from(*own),
            Self::Long(own) => f64::from(*own),
            Self::Huge(own) => *own as f64,
            Self::Single(own) => f64::from(*own),
            Self::Double(own) | Self::Date(own) => *own,
            Self::Currency(own) => *own as f64 / CENTS as f64,
            Self::Text(own) => parse_number(own, None).ok_or(Fault::TYPE)?,
            Self::Null => return Err(Fault::NULL),
            Self::Missing => return Err(Fault::OPTIONAL),
            Self::Object(Object::Nothing) => return Err(Fault::OBJECT),
            Self::Error(_) | Self::Object(_) | Self::Array(_) | Self::Record(_) => {
                return Err(Fault::TYPE);
            }
        })
    }

    /// Значение как число с учётом языка: «1,5» по-русски — полтора.
    pub fn number_in(&self, locale: Locale) -> Result<f64, Fault> {
        match self {
            Self::Text(own) => parse_number(own, Some(locale)).ok_or(Fault::TYPE),
            other => other.number(),
        }
    }

    /// Целое с округлением к чётному.
    pub fn whole(&self) -> Result<i64, Fault> {
        match self {
            Self::Huge(own) => Ok(*own),
            Self::Long(own) => Ok(i64::from(*own)),
            Self::Integer(own) => Ok(i64::from(*own)),
            other => whole(other.number()?),
        }
    }

    pub(crate) fn whole_in(&self, locale: Locale) -> Result<i64, Fault> {
        match self {
            Self::Text(_) => whole(self.number_in(locale)?),
            other => other.whole(),
        }
    }

    /// Индекс, размер или место: `Long`.
    pub fn long(&self, locale: Locale) -> Result<i32, Fault> {
        i32::try_from(self.whole_in(locale)?).map_err(|_| Fault::OVERFLOW)
    }

    pub fn truth(&self, locale: Locale) -> Result<bool, Fault> {
        match self {
            Self::Boolean(own) => Ok(*own),
            Self::Text(own) if own.eq_ignore_ascii_case("true") => Ok(true),
            Self::Text(own) if own.eq_ignore_ascii_case("false") => Ok(false),
            other => Ok(other.number_in(locale)? != 0.0),
        }
    }

    /// Текст значения, как у `CStr`.
    pub fn to_text(&self, locale: Locale) -> Result<Text, Fault> {
        let text = match self {
            Self::Text(own) => return Ok(own.clone()),
            Self::Empty => String::new(),
            Self::Boolean(own) => if *own { "True" } else { "False" }.to_owned(),
            Self::Byte(own) => own.to_string(),
            Self::Integer(own) => own.to_string(),
            Self::Long(own) => own.to_string(),
            Self::Huge(own) => own.to_string(),
            Self::Single(own) => decimal(&number_text(f64::from(*own), 7), locale),
            Self::Double(own) => decimal(&number_text(*own, 15), locale),
            Self::Currency(own) => decimal(&currency_text(*own), locale),
            Self::Date(own) => date_text(*own, locale)?,
            Self::Error(own) => format!("Error {own}"),
            Self::Null => return Err(Fault::NULL),
            Self::Missing => return Err(Fault::OPTIONAL),
            Self::Object(Object::Nothing) => return Err(Fault::OBJECT),
            Self::Object(_) | Self::Array(_) | Self::Record(_) => return Err(Fault::TYPE),
        };
        Ok(Text::from(text))
    }

    pub(crate) fn to_date(&self, locale: Locale) -> Result<f64, Fault> {
        let value = match self {
            Self::Text(own) => match date::parse(own, locale.is_american()) {
                Some(own) => own,
                None => self.number_in(locale)?,
            },
            other => other.number()?,
        };
        match date::Moment::of(value) {
            Some(_) => Ok(value),
            None => Err(Fault::TYPE),
        }
    }

    pub(crate) fn to_currency(&self, locale: Locale) -> Result<i64, Fault> {
        if let Self::Currency(own) = self {
            return Ok(*own);
        }
        whole(self.number_in(locale)? * CENTS as f64)
    }

    /// Приводит к типу переменной.
    pub(crate) fn coerce(self, kind: &Kind, locale: Locale) -> Result<Self, Fault> {
        let narrow = |value: &Self| value.whole_in(locale);
        Ok(match (kind, self) {
            (Kind::Variant, value) => value,
            (Kind::Boolean, value) => Self::Boolean(value.truth(locale)?),
            (Kind::Byte, value) => {
                Self::Byte(narrow(&value)?.try_into().map_err(|_| Fault::OVERFLOW)?)
            }
            (Kind::Integer, value) => {
                Self::Integer(narrow(&value)?.try_into().map_err(|_| Fault::OVERFLOW)?)
            }
            (Kind::Long, value) => {
                Self::Long(narrow(&value)?.try_into().map_err(|_| Fault::OVERFLOW)?)
            }
            (Kind::Huge, value) => Self::Huge(narrow(&value)?),
            (Kind::Single, value) => {
                let own = value.number_in(locale)? as f32;
                if own.is_infinite() {
                    return Err(Fault::OVERFLOW);
                }
                Self::Single(own)
            }
            (Kind::Double, value) => Self::Double(value.number_in(locale)?),
            (Kind::Currency, value) => Self::Currency(value.to_currency(locale)?),
            (Kind::Date, value) => Self::Date(value.to_date(locale)?),
            (Kind::Text, value) => Self::Text(value.to_text(locale)?),
            (Kind::Fixed(size), value) => {
                let text = value.to_text(locale)?;
                let size = *size as usize;
                let mut own: String = text.chars().take(size).collect();
                own.extend(std::iter::repeat_n(' ', size - own.chars().count()));
                Self::text(own)
            }
            (Kind::Record(name), Self::Record(own)) if own.name == *name => Self::Record(own),
            (Kind::Array(kind), Self::Array(own)) if own.kind == **kind => Self::Array(own),
            // `Dim a() As Variant` принимает и таблицу значений.
            (Kind::Array(kind), Self::Array(own)) if **kind == Kind::Variant => Self::Array(own),
            (Kind::Object | Kind::Class(_) | Kind::New(_), own @ Self::Object(_)) => own,
            _ => return Err(Fault::TYPE),
        })
    }
}

fn whole(value: f64) -> Result<i64, Fault> {
    let value = rounded(value);
    // Граница 2^63 в f64 точная, само число в i64 уже не помещается.
    let is_right = (-9_223_372_036_854_775_808.0..9_223_372_036_854_775_808.0).contains(&value);
    is_right.then_some(value as i64).ok_or(Fault::OVERFLOW)
}

fn decimal(text: &str, locale: Locale) -> String {
    match locale.decimal() {
        '.' => text.to_owned(),
        mark => text.replacen('.', &mark.to_string(), 1),
    }
}

fn currency_text(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let own = value.unsigned_abs();
    let (whole, rest) = (own / CENTS as u64, own % CENTS as u64);
    let text = format!("{sign}{whole}.{rest:04}");
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// Число с точкой и не более чем `digits` значащими цифрами.
pub(crate) fn number_text(value: f64, digits: usize) -> String {
    if value == 0.0 {
        return "0".to_owned();
    }
    let text = format!("{value:.*e}", digits - 1);
    let Some((mantissa, power)) = text.split_once('e') else {
        // Бесконечность и не-число.
        return text;
    };
    let power: i32 = power.parse().unwrap_or_default();
    let trim = |text: &str| match text.contains('.') {
        true => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
        false => text.to_owned(),
    };
    if power < -4 || power >= digits as i32 {
        let sign = if power < 0 { '-' } else { '+' };
        return format!("{}E{sign}{:02}", trim(mantissa), power.abs());
    }
    let places = usize::try_from(digits as i32 - 1 - power).unwrap_or_default();
    trim(&format!("{value:.places$}"))
}

fn date_text(value: f64, locale: Locale) -> Result<String, Fault> {
    let own = date::Moment::of(value).ok_or(Fault::TYPE)?;
    let has_time = (own.hour, own.minute, own.second) != (0, 0, 0);
    let day = match locale.is_american() {
        true => format!("{}/{}/{}", own.month, own.day, own.year),
        false => format!("{:02}.{:02}.{}", own.day, own.month, own.year),
    };
    let time = match locale.is_american() {
        true => {
            let half = if own.hour < 12 { "AM" } else { "PM" };
            let hour = (own.hour + 11) % 12 + 1;
            format!("{hour}:{:02}:{:02} {half}", own.minute, own.second)
        }
        false => format!("{}:{:02}:{:02}", own.hour, own.minute, own.second),
    };
    // Дата без целой части — просто время.
    Ok(match (value.trunc() == 0.0, has_time) {
        (true, _) => time,
        (false, true) => format!("{day} {time}"),
        (false, false) => day,
    })
}

/// Число из текста. Без языка разделитель — точка.
pub(crate) fn parse_number(text: &str, locale: Option<Locale>) -> Option<f64> {
    let text = text.trim();
    if let Some(own) = text.strip_prefix("&H").or_else(|| text.strip_prefix("&h")) {
        let own = own.trim_end_matches('&');
        return u32::from_str_radix(own, 16)
            .ok()
            .map(|own| f64::from(own.cast_signed()));
    }
    let mark = locale.map_or('.', Locale::decimal);
    let group = locale.map(Locale::group);
    let mut plain = String::with_capacity(text.len());
    for symbol in text.chars() {
        match symbol {
            _ if symbol == mark => plain.push('.'),
            _ if Some(symbol) == group => {}
            // В тысячах по-русски бывает и обычный, и узкий пробел.
            ' ' | '\u{202f}' if group == Some('\u{a0}') => {}
            '0'..='9' | '+' | '-' | 'e' | 'E' => plain.push(symbol),
            'd' | 'D' => plain.push('e'),
            _ => return None,
        }
    }
    let has_digit = plain.starts_with(|own: char| own.is_ascii_digit() || "+-.".contains(own))
        && plain.contains(|own: char| own.is_ascii_digit());
    let value: f64 = plain.parse().ok().filter(|_| has_digit)?;
    value.is_finite().then_some(value)
}

#[cfg(test)]
mod tests {
    use ro_i18n::Language;

    use super::*;

    const RUSSIAN: Locale = Locale {
        language: Language::Russian,
    };
    const ENGLISH: Locale = Locale {
        language: Language::English,
    };

    fn text(value: Value, locale: Locale) -> String {
        value.to_text(locale).unwrap().to_string()
    }

    #[test]
    fn numbers_are_written_like_in_office() {
        assert_eq!(text(Value::Double(0.1 + 0.2), ENGLISH), "0.3");
        assert_eq!(text(Value::Double(1.5), RUSSIAN), "1,5");
        assert_eq!(text(Value::Double(1e15), ENGLISH), "1E+15");
        assert_eq!(
            text(Value::Double(123_456_789_012_345.0), ENGLISH),
            "123456789012345"
        );
        assert_eq!(text(Value::Double(0.00001), ENGLISH), "1E-05");
        assert_eq!(text(Value::Single(0.1), ENGLISH), "0.1");
        assert_eq!(text(Value::Currency(-12_500), ENGLISH), "-1.25");
    }

    #[test]
    fn whole_numbers_round_to_even() {
        let whole = |own| Value::Double(own).whole().unwrap();
        assert_eq!(
            (whole(0.5), whole(1.5), whole(2.5), whole(-2.5)),
            (0, 2, 2, -2)
        );
        let big = Value::Double(40_000.0).coerce(&Kind::Integer, ENGLISH);
        assert_eq!(big.unwrap_err(), Fault::OVERFLOW);
    }

    #[test]
    fn text_becomes_a_number_by_the_language() {
        assert_eq!(parse_number("1 234,5", Some(RUSSIAN)), Some(1234.5));
        assert_eq!(parse_number("1,234.5", Some(ENGLISH)), Some(1234.5));
        assert_eq!(parse_number("1.5", Some(RUSSIAN)), None);
        assert_eq!(parse_number("12abc", Some(ENGLISH)), None);
        assert_eq!(parse_number("&HFF", None), Some(255.0));
    }
}
