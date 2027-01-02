//! Даты и время. День — число дней от 1 января 1 года, время — доли по 100 нс,
//! как в Power Query.

pub const TICKS_PER_SECOND: i64 = 10_000_000;
pub const TICKS_PER_MINUTE: i64 = 60 * TICKS_PER_SECOND;
pub const TICKS_PER_HOUR: i64 = 60 * TICKS_PER_MINUTE;
pub const TICKS_PER_DAY: i64 = 24 * TICKS_PER_HOUR;
/// День, которому в Excel соответствует серийный номер 0.
pub const EXCEL_EPOCH: i32 = 693_593;
/// 31 декабря 9999 года.
pub const LAST_DAY: i32 = 3_652_058;

pub fn is_leap(year: i32) -> bool {
    year % 4 == 0 && (year % 100 != 0 || year % 400 == 0)
}

pub fn month_length(year: i32, month: u32) -> u32 {
    match month {
        2 if is_leap(year) => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    }
}

pub fn day_number(year: i32, month: u32, day: u32) -> Option<i32> {
    if !(1..=9999).contains(&year)
        || !(1..=12).contains(&month)
        || day == 0
        || day > month_length(year, month)
    {
        return None;
    }
    let past = year - 1;
    let before: u32 = (1..month).map(|month| month_length(year, month)).sum();
    Some(past * 365 + past / 4 - past / 100 + past / 400 + (before + day) as i32 - 1)
}

pub fn civil(day: i32) -> (i32, u32, u32) {
    let mut rest = day;
    let eras = rest / 146_097;
    rest -= eras * 146_097;
    let centuries = (rest / 36_524).min(3);
    rest -= centuries * 36_524;
    let fours = rest / 1_461;
    rest -= fours * 1_461;
    let years = (rest / 365).min(3);
    rest -= years * 365;
    let year = eras * 400 + centuries * 100 + fours * 4 + years + 1;
    let mut month = 1;
    while rest >= month_length(year, month) as i32 {
        rest -= month_length(year, month) as i32;
        month += 1;
    }
    (year, month, rest as u32 + 1)
}

/// Воскресенье — 0.
pub fn weekday(day: i32) -> u32 {
    (day + 1).rem_euclid(7) as u32
}

pub fn add_months(day: i32, months: i64) -> Option<i32> {
    let (year, month, date) = civil(day);
    let total = i64::from(year) * 12 + i64::from(month) - 1 + months;
    let year = i32::try_from(total.div_euclid(12)).ok()?;
    let month = total.rem_euclid(12) as u32 + 1;
    if !(1..=9999).contains(&year) {
        return None;
    }
    day_number(year, month, date.min(month_length(year, month)))
}

pub fn split_time(ticks: i64) -> (u32, u32, u32, u32) {
    let ticks = ticks.rem_euclid(TICKS_PER_DAY);
    (
        (ticks / TICKS_PER_HOUR) as u32,
        (ticks % TICKS_PER_HOUR / TICKS_PER_MINUTE) as u32,
        (ticks % TICKS_PER_MINUTE / TICKS_PER_SECOND) as u32,
        (ticks % TICKS_PER_SECOND) as u32,
    )
}

pub fn split_moment(ticks: i64) -> (i32, i64) {
    (
        ticks.div_euclid(TICKS_PER_DAY) as i32,
        ticks.rem_euclid(TICKS_PER_DAY),
    )
}

pub fn is_day(day: i64) -> bool {
    (0..=i64::from(LAST_DAY)).contains(&day)
}

/// Секунды с дробью округляются до 100 нс.
pub fn seconds(number: f64) -> i64 {
    (number * TICKS_PER_SECOND as f64).round() as i64
}

pub fn days(number: f64) -> i64 {
    (number * TICKS_PER_DAY as f64).round() as i64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn days_survive_the_round_trip() {
        for day in (0..=LAST_DAY).step_by(97) {
            let (year, month, date) = civil(day);
            assert_eq!(day_number(year, month, date), Some(day));
        }
        assert_eq!(day_number(1899, 12, 30), Some(EXCEL_EPOCH));
        assert_eq!(day_number(9999, 12, 31), Some(LAST_DAY));
        // 2 января 2027 года — суббота.
        assert_eq!(weekday(day_number(2027, 1, 2).unwrap_or(0)), 6);
    }
}
