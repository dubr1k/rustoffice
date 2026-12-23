//! Дата и время по образцу Word: `d MMMM yyyy`, `dd.MM.yyyy HH:mm`.

use ro_i18n::Language;

/// Дата без пояса, как её видит читатель.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Moment {
    year: i64,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

impl Moment {
    /// Разбирает начало записи ISO 8601: `2026-12-22T13:00:00`.
    pub fn parse(text: &str) -> Option<Self> {
        let (date, time) = text.split_once('T').unwrap_or((text, ""));
        let mut date = date.splitn(3, '-');
        let year = date.next()?.parse().ok()?;
        let month = date.next()?.parse().ok()?;
        let day = date.next()?.parse().ok()?;
        let mut time = time.get(..8).unwrap_or("").split(':');
        let mut part = || time.next().and_then(|part| part.parse().ok()).unwrap_or(0);
        let is_known = (1..=12).contains(&month) && (1..=31).contains(&day);
        is_known.then(|| Self {
            year,
            month,
            day,
            hour: part(),
            minute: part(),
            second: part(),
        })
    }

    /// День недели с понедельника.
    fn weekday(&self) -> usize {
        const SHIFTS: [i64; 12] = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4];
        let year = self.year - i64::from(self.month < 3);
        let shift = SHIFTS[self.month as usize - 1] + i64::from(self.day);
        let from_sunday = year + year.div_euclid(4) - year.div_euclid(100) + year.div_euclid(400);
        (from_sunday + shift + 6).rem_euclid(7) as usize
    }

    pub fn format(&self, pattern: &str, language: Language) -> String {
        let mut output = String::new();
        let mut symbols = pattern.chars().peekable();
        while let Some(symbol) = symbols.next() {
            if symbol == '\'' {
                output.extend(symbols.by_ref().take_while(|next| *next != '\''));
                continue;
            }
            let mut count = 1;
            if symbol.is_ascii_alphabetic() {
                while symbols.next_if_eq(&symbol).is_some() {
                    count += 1;
                }
            }
            let next = symbols.peek().copied();
            output.push_str(&self.part(symbol, count, next, language));
        }
        output
    }

    fn part(&self, symbol: char, count: usize, next: Option<char>, language: Language) -> String {
        let number = |value: u32| match count {
            1 => value.to_string(),
            _ => format!("{value:02}"),
        };
        let half = match self.hour % 12 {
            0 => 12,
            hour => hour,
        };
        match (symbol, count) {
            ('d', 1 | 2) => number(self.day),
            ('d', 3) => language.pick(SHORT_DAYS_RU, SHORT_DAYS_EN)[self.weekday()].to_owned(),
            ('d', _) => language.pick(DAYS_RU, DAYS_EN)[self.weekday()].to_owned(),
            ('M', 1 | 2) => number(self.month),
            ('M', 3) => {
                let name = language.pick(MONTHS_RU, MONTHS_EN)[self.month as usize - 1];
                name.chars().take(3).collect()
            }
            ('M', _) => language.pick(MONTHS_RU, MONTHS_EN)[self.month as usize - 1].to_owned(),
            ('y', 1 | 2) => format!("{:02}", self.year.rem_euclid(100)),
            ('y', _) => format!("{:04}", self.year),
            ('H', _) => number(self.hour),
            ('h', _) => number(half),
            ('m', _) => number(self.minute),
            ('s', _) => number(self.second),
            ('a' | 'A', 1) if matches!(next, Some('m' | 'M' | '/')) => match self.hour < 12 {
                true => "a".to_owned(),
                false => "p".to_owned(),
            },
            _ => std::iter::repeat_n(symbol, count).collect(),
        }
    }
}

/// Родительный падеж: дата почти всегда стоит вместе с числом.
const MONTHS_RU: [&str; 12] = [
    "января",
    "февраля",
    "марта",
    "апреля",
    "мая",
    "июня",
    "июля",
    "августа",
    "сентября",
    "октября",
    "ноября",
    "декабря",
];
const MONTHS_EN: [&str; 12] = [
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
];
const DAYS_RU: [&str; 7] = [
    "понедельник",
    "вторник",
    "среда",
    "четверг",
    "пятница",
    "суббота",
    "воскресенье",
];
const DAYS_EN: [&str; 7] = [
    "Monday",
    "Tuesday",
    "Wednesday",
    "Thursday",
    "Friday",
    "Saturday",
    "Sunday",
];
const SHORT_DAYS_RU: [&str; 7] = ["пн", "вт", "ср", "чт", "пт", "сб", "вс"];
const SHORT_DAYS_EN: [&str; 7] = ["Mon", "Tue", "Wed", "Thu", "Fri", "Sat", "Sun"];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_follow_the_pattern() {
        let moment = Moment::parse("2026-12-22T13:05:09+03:00").unwrap();
        let show = |pattern, language| moment.format(pattern, language);
        assert_eq!(
            show("d MMMM yyyy 'г.'", Language::Russian),
            "22 декабря 2026 г."
        );
        assert_eq!(
            show("dddd, dd.MM.yy", Language::English),
            "Tuesday, 22.12.26"
        );
        assert_eq!(show("HH:mm:ss", Language::English), "13:05:09");
        assert!(Moment::parse("вчера").is_none());
    }
}
