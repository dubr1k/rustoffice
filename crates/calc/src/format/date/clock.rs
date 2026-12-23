//! Округление времени и перевод серийного номера в день календаря.

use super::{Section, Token, Unit};
use crate::datetime::OFFSET_1904;

/// Длительность и дата используют одну точность, но разные начала отсчёта.
pub(super) struct Clock {
    pub day: f64,
    pub seconds: u64,
    fraction: u64,
    places: usize,
}

impl Clock {
    pub fn new(section: &Section, value: f64, date_1904: bool, russian_mac: bool) -> Option<Self> {
        let places = section
            .tokens
            .iter()
            .find_map(|token| match token {
                Token::Fraction(places) => Some(*places),
                _ => None,
            })
            .unwrap_or(0)
            .min(3);
        let show_seconds = section.tokens.iter().any(|token| {
            matches!(
                token,
                Token::Date(Unit::Second, _) | Token::Elapsed(Unit::Second, _)
            )
        });
        // Одна мера длительности, например [ч] или [м] с подписью, не
        // запрашивает календарную дату. Она может выходить за диапазон дат.
        let elapsed_only = russian_mac
            && !section.tokens.iter().any(|token| {
                matches!(token, Token::Date(..) | Token::Half(_) | Token::Fraction(_))
            });
        if value < 0.0 && !date_1904 && !elapsed_only {
            return None;
        }
        let step = 10_u64.pow(places as u32);
        let scaled = value.abs() * 86_400.0 * step as f64;
        if !(0.0..u64::MAX as f64).contains(&scaled) {
            return None;
        }
        // В русском Excel на Mac даже маска без секунд переносит последнюю
        // половину секунды на следующую минуту, иногда и на следующие сутки.
        let ticks = if russian_mac || show_seconds || places > 0 {
            scaled.round()
        } else {
            (scaled + 1e-6).floor()
        } as u64;
        let seconds = ticks / step;
        let day = if elapsed_only {
            0.0
        } else {
            let offset = if date_1904 { OFFSET_1904 } else { 0.0 };
            (seconds / 86_400) as f64 + offset
        };
        Some(Self {
            day,
            seconds,
            fraction: ticks % step,
            places,
        })
    }

    pub fn elapsed(&self, unit: Unit) -> u64 {
        match unit {
            Unit::Hour => self.seconds / 3600,
            Unit::Minute => self.seconds / 60,
            _ => self.seconds,
        }
    }

    pub fn write_fraction(&self, output: &mut String, mark: char, count: usize) {
        output.push(mark);
        output.push_str(&format!("{:0width$}", self.fraction, width = self.places));
        output.extend(std::iter::repeat_n('0', count.saturating_sub(self.places)));
    }
}
