//! Табличная хиджра в масках ТЕКСТ русского Excel для Mac. Это
//! арифметический календарь, не календарь наблюдений за Луной.

use crate::datetime::{Date, MAX_SERIAL};

/// От 18 июля 622 года до 30 декабря 1899 года по продолженному
/// григорианскому календарю. После февраля 1900 прибавляем номер дня Excel.
const EPOCH_OFFSET: u32 = 466_580;

/// В 30 годах по 354 дня и 11 дополнительных дней.
const CYCLE: u32 = 10_631;

pub(super) fn from_day(day: f64) -> Option<Date> {
    if !(0.0..=MAX_SERIAL).contains(&day) {
        return None;
    }
    let serial = day as u32;
    let absolute = EPOCH_OFFSET
        + match serial {
            // Серийные номера 0 и 1 дают одно число месяца. Нереальному
            // 29 февраля 1900 года дата в календаре хиджры не соответствует.
            0 => 2,
            1..=59 => serial + 1,
            60 => return None,
            _ => serial,
        };
    // Перед началом года y прошло floor((10631*y - 10616) / 30)
    // дней. Берём последний год, который уже начался. Excel добавляет
    // день в 15-м году цикла, а следующий год обычный.
    let year = (30 * absolute + CYCLE + 14) / CYCLE;
    let first = 354 * (year - 1) + (11 * year + 4) / 30;
    let mut remaining = absolute - first;
    let mut month = 1;
    // Нечётные месяцы по 30 дней, чётные по 29. Високосный день
    // принадлежит двенадцатому месяцу и не начинает новый год.
    while month < 12 {
        let length = 29 + month % 2;
        if remaining < length {
            break;
        }
        remaining -= length;
        month += 1;
    }
    Some(Date {
        year: year as i32,
        month,
        day: remaining + 1,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_full_cycle_follows_the_observed_month_lengths() {
        let mut current = from_day(40000.0).unwrap();
        for day in 40001..=40000 + CYCLE {
            let extended = matches!(
                current.year % 30,
                2 | 5 | 7 | 10 | 13 | 15 | 18 | 21 | 24 | 26 | 29
            );
            let length = if current.month % 2 == 1 || current.month == 12 && extended {
                30
            } else {
                29
            };
            current.day += 1;
            if current.day > length {
                current.day = 1;
                current.month += 1;
                if current.month == 13 {
                    current.month = 1;
                    current.year += 1;
                }
            }
            assert_eq!(from_day(day.into()), Some(current), "{day}");
        }
        assert_eq!(
            current,
            Date {
                year: 1460,
                month: 7,
                day: 14
            }
        );
    }
}
