//! Даты VBA: число дней от 30 декабря 1899 года, время — дробная часть.

/// 1 января 100 года и 31 декабря 9999 года.
const FIRST: i64 = -657_434;
const LAST: i64 = 2_958_465;
/// Сутки от начала счёта Unix до начала счёта VBA.
const UNIX: i64 = 25_569;

const MONTHS: [[&str; 2]; 12] = [
    ["jan", "янв"],
    ["feb", "фев"],
    ["mar", "мар"],
    ["apr", "апр"],
    ["may", "ма"],
    ["jun", "июн"],
    ["jul", "июл"],
    ["aug", "авг"],
    ["sep", "сен"],
    ["oct", "окт"],
    ["nov", "ноя"],
    ["dec", "дек"],
];

/// Разобранная дата.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Moment {
    pub year: i64,
    pub month: i64,
    pub day: i64,
    pub hour: i64,
    pub minute: i64,
    pub second: i64,
}

impl Moment {
    /// Раскладывает число. У дат до 1899 года время отсчитывается вперёд от
    /// целой части, хотя само число отрицательное.
    pub fn of(serial: f64) -> Option<Self> {
        if !(FIRST as f64..(LAST + 1) as f64).contains(&serial) {
            return None;
        }
        let mut days = serial.trunc() as i64;
        let mut seconds = (serial.fract().abs() * 86_400.0).round() as i64;
        if seconds == 86_400 {
            seconds = 0;
            days += 1;
        }
        let (year, month, day) = civil(days);
        Some(Self {
            year,
            month,
            day,
            hour: seconds / 3600,
            minute: seconds / 60 % 60,
            second: seconds % 60,
        })
    }

    /// Воскресенье — 1.
    pub fn weekday(self) -> i64 {
        (days(self.year, self.month, self.day) + 6).rem_euclid(7) + 1
    }
}

/// Число по дате. Лишние месяцы и дни переносятся, как у `DateSerial`.
pub fn date(year: i64, month: i64, day: i64) -> Option<f64> {
    let limit = 1_000_000;
    if [year, month, day].iter().any(|own| own.abs() > limit) {
        return None;
    }
    let months = year * 12 + month - 1;
    let days = days(months.div_euclid(12), months.rem_euclid(12) + 1, 1) + day - 1;
    (FIRST..=LAST).contains(&days).then_some(days as f64)
}

/// Доля суток. Лишние минуты и секунды переносятся.
pub fn time(hour: i64, minute: i64, second: i64) -> f64 {
    let (hour, minute, second) = (hour as f64, minute as f64, second as f64);
    (hour * 3600.0 + minute * 60.0 + second) / 86_400.0
}

/// Складывает целую дату и время с учётом дат до начала счёта.
pub fn join(date: f64, time: f64) -> f64 {
    match date < 0.0 {
        true => date - time,
        false => date + time,
    }
}

pub fn month_length(year: i64, month: i64) -> i64 {
    match month {
        2 if year % 4 == 0 && (year % 100 != 0 || year % 400 == 0) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

/// Дни от начала счёта VBA по григорианскому календарю.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let own = year - era * 400;
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let of_era = own * 365 + own / 4 - own / 100 + of_year;
    era * 146_097 + of_era - 719_468 + UNIX
}

fn civil(days: i64) -> (i64, i64, i64) {
    let days = days - UNIX + 719_468;
    let era = days.div_euclid(146_097);
    let own = days.rem_euclid(146_097);
    let year = (own - own / 1460 + own / 36_524 - own / 146_096) / 365;
    let of_year = own - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    let year = year + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

enum Part {
    Number(i64, usize),
    Month(i64),
    Afternoon(bool),
}

/// Дата из текста. `is_american` — месяц стоит раньше дня.
pub fn parse(text: &str, is_american: bool) -> Option<f64> {
    let text = text.trim();
    if text.is_empty() || text.len() > 64 {
        return None;
    }
    let mut dates: Vec<Part> = Vec::new();
    let mut clock: Option<Vec<i64>> = None;
    let mut afternoon = None;
    for word in text.split([' ', ',']).filter(|word| !word.is_empty()) {
        if word.contains(':') {
            let own: Option<Vec<i64>> = word.split(':').map(|own| own.parse().ok()).collect();
            if clock.replace(own?).is_some() {
                return None;
            }
            continue;
        }
        for word in word.split(['/', '-', '.']).filter(|word| !word.is_empty()) {
            match part(word)? {
                Part::Afternoon(own) => {
                    // `3 PM`: часы без минут.
                    if clock.is_none() {
                        let Some(Part::Number(hour, _)) = dates.pop() else {
                            return None;
                        };
                        clock = Some(vec![hour]);
                    }
                    afternoon = Some(own);
                }
                own => dates.push(own),
            }
        }
    }
    let time = match clock {
        Some(own) => Some(clock_time(&own, afternoon)?),
        None => None,
    };
    if dates.is_empty() {
        return time;
    }
    Some(join(calendar(&dates, is_american)?, time.unwrap_or(0.0)))
}

fn part(word: &str) -> Option<Part> {
    if word.bytes().all(|own| own.is_ascii_digit()) {
        return Some(Part::Number(word.parse().ok()?, word.len()));
    }
    let word = word.to_lowercase();
    match word.as_str() {
        "am" => return Some(Part::Afternoon(false)),
        "pm" => return Some(Part::Afternoon(true)),
        _ => {}
    }
    let month = MONTHS.iter().position(|names| {
        // «мая» и «май» короче остальных и похожи на «март».
        let is_may = names[1] == "ма" && matches!(word.as_str(), "май" | "мая");
        word.starts_with(names[0]) || is_may || (names[1] != "ма" && word.starts_with(names[1]))
    });
    Some(Part::Month(month? as i64 + 1))
}

fn clock_time(own: &[i64], afternoon: Option<bool>) -> Option<f64> {
    let (mut hour, minute, second) = match *own {
        [hour] => (hour, 0, 0),
        [hour, minute] => (hour, minute, 0),
        [hour, minute, second] => (hour, minute, second),
        _ => return None,
    };
    if let Some(is_afternoon) = afternoon {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if is_afternoon { 12 } else { 0 };
    }
    let is_right = hour < 24 && minute < 60 && second < 60;
    is_right.then(|| time(hour, minute, second))
}

fn calendar(parts: &[Part], is_american: bool) -> Option<f64> {
    let this_year = || Moment::of(now()).map(|own| own.year);
    let (year, month, day) = match *parts {
        [
            Part::Month(month),
            Part::Number(day, _),
            Part::Number(year, size),
        ]
        | [
            Part::Number(day, _),
            Part::Month(month),
            Part::Number(year, size),
        ] => (full(year, size), month, day),
        [Part::Month(month), Part::Number(year, 3..)] => (year, month, 1),
        [Part::Month(month), Part::Number(day, _)] | [Part::Number(day, _), Part::Month(month)] => {
            (this_year()?, month, day)
        }
        [
            Part::Number(year, 3..),
            Part::Number(month, _),
            Part::Number(day, _),
        ] => (year, month, day),
        [
            Part::Number(one, _),
            Part::Number(other, _),
            Part::Number(year, size),
        ] => {
            let (month, day) = ordered(one, other, is_american);
            (full(year, size), month, day)
        }
        [Part::Number(one, _), Part::Number(other, _)] => {
            let (month, day) = ordered(one, other, is_american);
            (this_year()?, month, day)
        }
        _ => return None,
    };
    let is_right = (1..=12).contains(&month)
        && (100..=9999).contains(&year)
        && (1..=month_length(year, month)).contains(&day);
    is_right.then(|| date(year, month, day))?
}

/// Месяц и день. Если на месте месяца число больше 12, порядок обратный.
fn ordered(one: i64, other: i64, is_american: bool) -> (i64, i64) {
    match (is_american, one > 12, other > 12) {
        (true, false, _) | (false, false, true) => (one, other),
        _ => (other, one),
    }
}

/// Две цифры года: до 29 — этот век, дальше прошлый.
fn full(year: i64, size: usize) -> i64 {
    match (size > 2, year < 30) {
        (true, _) => year,
        (false, true) => year + 2000,
        (false, false) => year + 1900,
    }
}

/// Сейчас по всемирному времени. Местное даёт программа-хозяин.
fn now() -> f64 {
    let since = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH);
    since.map_or(0.0, |own| own.as_secs_f64() / 86_400.0) + UNIX as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_match_the_serial_numbers_of_office() {
        assert_eq!(date(1899, 12, 30), Some(0.0));
        assert_eq!(date(1900, 1, 1), Some(2.0));
        assert_eq!(date(2026, 12, 22), Some(46_378.0));
        assert_eq!(date(2026, 14, 0), date(2027, 1, 31));
        let own = Moment::of(46_378.5).unwrap();
        assert_eq!((own.year, own.month, own.day, own.hour), (2026, 12, 22, 12));
        assert_eq!(own.weekday(), 3);
    }

    #[test]
    fn text_is_read_in_both_orders() {
        let day = date(2026, 2, 1);
        assert_eq!(parse("2/1/2026", true), day);
        assert_eq!(parse("01.02.2026", false), day);
        assert_eq!(parse("1 февраля 2026", false), day);
        assert_eq!(parse("Feb 1, 2026", true), day);
        assert_eq!(parse("2026-02-01", false), day);
        assert_eq!(parse("3:30 PM", true), Some(time(15, 30, 0)));
        assert_eq!(parse("31/02/2026", false), None);
        assert_eq!(parse("привет", false), None);
    }
}
