//! Дата и время из файлов Office: `xsd:dateTime` без календарной библиотеки.

const DAY: i64 = 86_400;

/// Секунды от начала 1970 года по UTC.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Moment(pub i64);

impl Moment {
    /// Разбирает `2026-12-21T10:30:00.000Z`. Время без пояса считается временем
    /// по UTC, доли секунды отбрасываются.
    pub fn parse(text: &str) -> Option<Self> {
        let (date, time) = text.trim().split_once('T')?;
        let mut date = date.splitn(3, '-').map(str::parse::<i64>);
        let mut next = || date.next()?.ok();
        let (year, month, day) = (next()?, next()?, next()?);
        let is_date =
            (1..=9999).contains(&year) && (1..=12).contains(&month) && (1..=31).contains(&day);
        let (time, zone) = match time.find(['Z', '+', '-']) {
            Some(at) => (time.get(..at)?, zone(time.get(at..)?)?),
            None => (time, 0),
        };
        let time = time.split('.').next()?;
        let mut time = time.splitn(3, ':').map(str::parse::<i64>);
        let mut next = || time.next()?.ok();
        let (hour, minute, second) = (next()?, next()?, next()?);
        let is_time =
            (0..=24).contains(&hour) && (0..60).contains(&minute) && (0..=60).contains(&second);
        (is_date && is_time).then(|| {
            let seconds = hour * 3600 + minute * 60 + second;
            Self(days(year, month, day) * DAY + seconds - zone * 60)
        })
    }

    #[must_use]
    pub fn shift(self, minutes: i64) -> Self {
        Self(self.0.saturating_add(minutes.saturating_mul(60)))
    }

    /// Запись для файла: `2026-12-21T10:30:00.000`.
    pub fn to_iso(self) -> String {
        let (year, month, day) = date(self.0.div_euclid(DAY));
        let rest = self.0.rem_euclid(DAY);
        let (hour, minute, second) = (rest / 3600, rest / 60 % 60, rest % 60);
        format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}.000")
    }

    /// Запись для чтения: `2026-12-21 10:30`.
    pub fn to_short(self) -> String {
        self.to_iso()[..16].replace('T', " ")
    }
}

/// Сдвиг пояса в минутах: `Z`, `+03:00`, `-05:30`.
fn zone(text: &str) -> Option<i64> {
    let sign = match text.as_bytes().first()? {
        b'Z' => return Some(0),
        b'-' => -1,
        _ => 1,
    };
    let (hours, minutes) = text.get(1..)?.split_once(':')?;
    let (hours, minutes) = (hours.parse::<i64>().ok()?, minutes.parse::<i64>().ok()?);
    let is_known = (0..=14).contains(&hours) && (0..60).contains(&minutes);
    is_known.then_some(sign * (hours * 60 + minutes))
}

/// Дней от 1 января 1970 года. Год начинается с марта: тогда високосный день
/// стоит последним.
fn days(year: i64, month: i64, day: i64) -> i64 {
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let of_era = year.rem_euclid(400);
    let of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    era * 146_097 + of_era * 365 + of_era / 4 - of_era / 100 + of_year - 719_468
}

/// Обратное действие к [`days`]. Годы за пределами четырёх цифр прижимаются.
fn date(days: i64) -> (i64, i64, i64) {
    let days = days.clamp(-719_162, 2_932_896) + 719_468;
    let era = days.div_euclid(146_097);
    let of_era = days.rem_euclid(146_097);
    let year = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let shifted = (5 * of_year + 2) / 153;
    let day = of_year - (153 * shifted + 2) / 5 + 1;
    let month = if shifted < 10 {
        shifted + 3
    } else {
        shifted - 9
    };
    (year + era * 400 + i64::from(month <= 2), month, day)
}
