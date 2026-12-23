//! Условия календарного отбора хранятся отдельно от точных значений.
//! Строка «2026» без группы по-прежнему обозначает число или текст.

use crate::{EditError, Workbook};
use ro_calc::{CellKey, Value, datetime::Date};
use ro_i18n::Phrase;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub enum DateGroup {
    Month,
    Year,
    Mixed,
}

pub(super) const CALENDAR: Phrase = Phrase::new(
    "период отбора. Укажите ГГГГ, ГГГГ-Q1 или ГГГГ-ММ, вместе с ними можно ГГГГ-ММ-ДД. Выберите столбец календарных дат",
    "a filter period. Use YYYY, YYYY-Q1 or YYYY-MM, YYYY-MM-DD can go with them, and select a calendar date column",
);

impl DateGroup {
    pub fn name(self) -> &'static str {
        match self {
            Self::Month => "month",
            Self::Year => "year",
            Self::Mixed => "mixed",
        }
    }

    /// В XLSX нет отдельного признака смешанного фильтра. Различаем
    /// его при открытии по точности записанных периодов.
    pub fn accepts<'a>(self, values: impl IntoIterator<Item = &'a String>) -> bool {
        let mut lengths = 0u16;
        for value in values {
            if self.parse(value).is_none() {
                return false;
            }
            lengths |= 1 << value.len();
        }
        lengths != 0 && (self != Self::Mixed || lengths.count_ones() > 1)
    }

    pub fn parse(self, value: &str) -> Option<(u32, Option<u32>, Option<u32>)> {
        let digits = |part: &str| {
            part.bytes()
                .all(|b| b.is_ascii_digit())
                .then(|| part.parse::<u32>().ok())
                .flatten()
        };
        let year = digits(value.get(..4)?)?;
        if !(1900..=9999).contains(&year) {
            return None;
        }
        if value.len() == 4 && self != Self::Month {
            return Some((year, None, None));
        }
        if self == Self::Year || value.as_bytes().get(4) != Some(&b'-') {
            return None;
        }
        let month = digits(value.get(5..7)?)?;
        if !(1..=12).contains(&month) {
            return None;
        }
        if value.len() == 7 {
            return Some((year, Some(month), None));
        }
        if self != Self::Mixed || value.len() != 10 || value.as_bytes()[7] != b'-' {
            return None;
        }
        let day = digits(value.get(8..)?)?;
        ro_calc::datetime::parse_date(value, ro_i18n::Language::English)?;
        Some((year, Some(month), Some(day)))
    }

    fn key(self, date: Date) -> String {
        match self {
            Self::Month => format!("{:04}-{:02}", date.year, date.month),
            Self::Mixed => format!("{:04}-{:02}-{:02}", date.year, date.month, date.day),
            Self::Year => format!("{:04}", date.year),
        }
    }
}

impl Workbook {
    pub(super) fn grouped_value(
        &self,
        key: CellKey,
        group: Option<DateGroup>,
    ) -> Result<String, EditError> {
        let Some(group) = group else {
            return self.filter_value(key);
        };
        let view = self.book.view(key);
        if view.state != ro_calc::CalculationState::Current || view.spilled_from.is_some() {
            return Err(EditError::Locked(CALENDAR));
        }
        if view.value == Value::Blank {
            return Ok(String::new());
        }
        let date = self
            .calendar_day(key, true)
            .ok_or(EditError::Locked(CALENDAR))?;
        Ok(group.key(date))
    }
}
