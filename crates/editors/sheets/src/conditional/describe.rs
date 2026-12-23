//! Правило словами: для списка в окне и для агентов.

use ro_i18n::{Language, Phrase, tr};

use super::{Comparison, Condition, ConditionalRule, Period, TextMatch, operand_text};

impl Period {
    pub const ALL: [Self; 10] = [
        Self::Yesterday,
        Self::Today,
        Self::Tomorrow,
        Self::LastSevenDays,
        Self::LastWeek,
        Self::ThisWeek,
        Self::NextWeek,
        Self::LastMonth,
        Self::ThisMonth,
        Self::NextMonth,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Yesterday => Phrase::new("вчера", "yesterday"),
            Self::Today => Phrase::new("сегодня", "today"),
            Self::Tomorrow => Phrase::new("завтра", "tomorrow"),
            Self::LastSevenDays => Phrase::new("последние 7 дней", "last 7 days"),
            Self::LastWeek => Phrase::new("прошлая неделя", "last week"),
            Self::ThisWeek => Phrase::new("эта неделя", "this week"),
            Self::NextWeek => Phrase::new("следующая неделя", "next week"),
            Self::LastMonth => Phrase::new("прошлый месяц", "last month"),
            Self::ThisMonth => Phrase::new("этот месяц", "this month"),
            Self::NextMonth => Phrase::new("следующий месяц", "next month"),
        }
    }
}

impl Comparison {
    pub fn title(self) -> Phrase {
        match self {
            Self::Greater => Phrase::new("Больше", "Greater than"),
            Self::Less => Phrase::new("Меньше", "Less than"),
            Self::GreaterOrEqual => Phrase::new("Не меньше", "At least"),
            Self::LessOrEqual => Phrase::new("Не больше", "At most"),
            Self::Equal => Phrase::new("Равно", "Equal to"),
            Self::NotEqual => Phrase::new("Не равно", "Not equal to"),
            Self::Between => Phrase::new("Между", "Between"),
            Self::NotBetween => Phrase::new("Вне границ", "Not between"),
        }
    }
}

impl TextMatch {
    pub fn title(self) -> Phrase {
        match self {
            Self::Contains => Phrase::new("Текст содержит", "Text contains"),
            Self::Lacks => Phrase::new("Текст не содержит", "Text does not contain"),
            Self::Begins => Phrase::new("Текст начинается с", "Text begins with"),
            Self::Ends => Phrase::new("Текст заканчивается на", "Text ends with"),
        }
    }
}

impl ConditionalRule {
    /// Области правила через запятую.
    pub fn area(&self) -> String {
        let ranges: Vec<String> = self.ranges.iter().map(ToString::to_string).collect();
        ranges.join(", ")
    }

    pub fn describe(&self, language: Language) -> String {
        self.condition.describe(language)
    }
}

impl Condition {
    pub fn describe(&self, language: Language) -> String {
        let pick = |russian: &'static str, english| language.pick(russian, english).to_owned();
        match self {
            Self::Compare {
                comparison,
                first,
                second,
            } => {
                let title = comparison.title().get(language);
                let first = operand_text(first, language);
                match second {
                    Some(second) => {
                        let second = operand_text(second, language);
                        tr!(
                            language,
                            "{title}: {first} и {second}",
                            "{title} {first} and {second}"
                        )
                    }
                    None => format!("{title} {first}"),
                }
            }
            Self::Formula(text) => {
                let text = operand_text(text, language);
                tr!(language, "Формула {text}", "Formula {text}")
            }
            Self::Text { kind, text } => {
                let title = kind.title().get(language);
                tr!(language, "{title} «{text}»", "{title} “{text}”")
            }
            Self::Blank(true) => pick("Пустые ячейки", "Blank cells"),
            Self::Blank(false) => pick("Заполненные ячейки", "Cells with content"),
            Self::Error(true) => pick("Ошибки", "Errors"),
            Self::Error(false) => pick("Без ошибок", "No errors"),
            Self::Repeated { is_unique: false } => pick("Повторяющиеся значения", "Duplicates"),
            Self::Repeated { is_unique: true } => pick("Уникальные значения", "Unique values"),
            Self::Top {
                count,
                is_percent,
                is_bottom,
            } => {
                let unit = if *is_percent { "%" } else { "" };
                match is_bottom {
                    false => tr!(language, "Наибольшие: {count}{unit}", "Top {count}{unit}"),
                    true => tr!(
                        language,
                        "Наименьшие: {count}{unit}",
                        "Bottom {count}{unit}"
                    ),
                }
            }
            Self::Average {
                is_below,
                includes_equal,
                deviations,
            } => {
                let title = match (is_below, includes_equal) {
                    (false, false) => pick("Выше среднего", "Above average"),
                    (true, false) => pick("Ниже среднего", "Below average"),
                    (false, true) => pick("Не ниже среднего", "At or above average"),
                    (true, true) => pick("Не выше среднего", "At or below average"),
                };
                match deviations {
                    0 => title,
                    count => tr!(
                        language,
                        "{title} на {count} станд. откл.",
                        "{title} by {count} std dev"
                    ),
                }
            }
            Self::Period(period) => {
                let title = period.title().get(language);
                tr!(language, "Дата: {title}", "Date: {title}")
            }
            Self::Scale(stops) => match stops.len() {
                3 => pick("Шкала из трёх цветов", "Three-color scale"),
                _ => pick("Шкала из двух цветов", "Two-color scale"),
            },
            Self::Bar(_) => pick("Гистограмма", "Data bars"),
            Self::Icons(icons) => {
                let name = icons.set.name();
                tr!(language, "Значки {name}", "Icons {name}")
            }
            Self::Foreign(name) => tr!(
                language,
                "Правило {name}, сохраняется без показа",
                "Rule {name}, kept but not shown"
            ),
        }
    }
}
