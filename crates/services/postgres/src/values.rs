//! Значения из текстовой записи PostgreSQL.

/// Тип столбца, насколько его различает Power Query.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Logical,
    Integer,
    Number,
    Text,
    Date,
    Time,
    Moment,
    /// Момент с часовым поясом. Сеанс идёт в UTC.
    Instant,
    Bytes,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub name: String,
    pub kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Day {
    pub year: i32,
    pub month: u32,
    pub day: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Datum {
    Logical(bool),
    Number(f64),
    /// Текст, а также всё, что не помещается в тип столбца: `infinity`, годы до
    /// нашей эры, целые числа длиннее точности числа.
    Text(String),
    Date(Day),
    /// Доли по 100 нс от полуночи.
    Time(i64),
    Moment(Day, i64),
    Bytes(Vec<u8>),
}

impl Kind {
    pub(crate) fn of(oid: u32) -> Self {
        match oid {
            16 => Self::Logical,
            20 | 21 | 23 | 26 => Self::Integer,
            700 | 701 | 1700 => Self::Number,
            1082 => Self::Date,
            1083 => Self::Time,
            1114 => Self::Moment,
            1184 => Self::Instant,
            17 => Self::Bytes,
            _ => Self::Text,
        }
    }

    pub(crate) fn read(self, text: &str) -> Datum {
        let found = match self {
            Self::Logical => match text {
                "t" => Some(Datum::Logical(true)),
                "f" => Some(Datum::Logical(false)),
                _ => None,
            },
            Self::Integer => text
                .parse::<i64>()
                .ok()
                // Дальше соседние целые уже неразличимы.
                .filter(|own| own.unsigned_abs() <= 1 << 53)
                .map(|own| Datum::Number(own as f64)),
            Self::Number => text
                .parse::<f64>()
                .ok()
                .filter(|own| own.is_finite())
                .map(Datum::Number),
            Self::Date => day(text).map(Datum::Date),
            Self::Time => time(text).map(Datum::Time),
            Self::Moment | Self::Instant => moment(text),
            Self::Bytes => bytes(text).map(Datum::Bytes),
            Self::Text => None,
        };
        found.unwrap_or_else(|| Datum::Text(text.to_owned()))
    }
}

fn day(text: &str) -> Option<Day> {
    let mut parts = text.splitn(3, '-');
    let own = Day {
        year: parts.next()?.parse().ok()?,
        month: parts.next()?.parse().ok()?,
        day: parts.next()?.parse().ok()?,
    };
    (1..=9999).contains(&own.year).then_some(own)
}

fn time(text: &str) -> Option<i64> {
    let (whole, part) = text.split_once('.').unwrap_or((text, ""));
    let mut parts = whole.splitn(3, ':').map(str::parse::<i64>);
    let (hour, minute, second) = (
        parts.next()?.ok()?,
        parts.next()?.ok()?,
        parts.next()?.ok()?,
    );
    if part.len() > 7 || !part.bytes().all(|own| own.is_ascii_digit()) {
        return None;
    }
    let part: i64 = format!("{part:0<7}").parse().ok()?;
    let seconds = hour * 3_600 + minute * 60 + second;
    (0..86_400)
        .contains(&seconds)
        .then_some(seconds * 10_000_000 + part)
}

fn moment(text: &str) -> Option<Datum> {
    // Сеанс идёт в UTC, поэтому смещение всегда нулевое.
    let text = text.strip_suffix("+00").unwrap_or(text);
    let (date, clock) = text.split_once(' ')?;
    Some(Datum::Moment(day(date)?, time(clock)?))
}

fn bytes(text: &str) -> Option<Vec<u8>> {
    let digits = text.strip_prefix("\\x")?.as_bytes();
    let (pairs, rest) = digits.as_chunks::<2>();
    if !rest.is_empty() {
        return None;
    }
    let digit = |own: u8| char::from(own).to_digit(16);
    pairs
        .iter()
        .map(|[high, low]| Some((digit(*high)? * 16 + digit(*low)?) as u8))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_keep_what_does_not_fit_as_text() {
        let text = |own: &str| Datum::Text(own.to_owned());
        assert_eq!(Kind::Integer.read("-42"), Datum::Number(-42.0));
        assert_eq!(
            Kind::Integer.read("9223372036854775807"),
            text("9223372036854775807")
        );
        assert_eq!(Kind::Number.read("1.50"), Datum::Number(1.5));
        assert_eq!(Kind::Number.read("NaN"), text("NaN"));
        let own = Day {
            year: 2026,
            month: 2,
            day: 3,
        };
        assert_eq!(Kind::Date.read("2026-02-03"), Datum::Date(own));
        assert_eq!(Kind::Date.read("infinity"), text("infinity"));
        assert_eq!(Kind::Date.read("0044-03-15 BC"), text("0044-03-15 BC"));
        assert_eq!(
            Kind::Instant.read("2026-02-03 01:02:03.5+00"),
            Datum::Moment(own, 37_235_000_000)
        );
        assert_eq!(Kind::Time.read("24:00:00"), text("24:00:00"));
        assert_eq!(Kind::Bytes.read("\\x00ff"), Datum::Bytes(vec![0, 255]));
        assert_eq!(Kind::Bytes.read("\\xzz"), text("\\xzz"));
        assert_eq!(Kind::Logical.read("t"), Datum::Logical(true));
    }
}
