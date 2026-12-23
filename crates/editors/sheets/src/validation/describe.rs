//! Проверка данных словами: для окна и для агентов.

use ro_calc::syntax::Expr;
use ro_i18n::{Language, Phrase, tr};

use super::{Criterion, Quantity, Severity, Validation, validation_limit_text};
use crate::operand_text;
use crate::references::parse;

impl Quantity {
    pub const ALL: [Self; 5] = [
        Self::Whole,
        Self::Decimal,
        Self::Date,
        Self::Time,
        Self::Length,
    ];

    pub fn title(self) -> Phrase {
        match self {
            Self::Whole => Phrase::new("Целое число", "Whole number"),
            Self::Decimal => Phrase::new("Число", "Number"),
            Self::Date => Phrase::new("Дата", "Date"),
            Self::Time => Phrase::new("Время", "Time"),
            Self::Length => Phrase::new("Длина текста", "Text length"),
        }
    }
}

impl Severity {
    pub const ALL: [Self; 3] = [Self::Stop, Self::Warning, Self::Information];

    pub fn title(self) -> Phrase {
        match self {
            Self::Stop => Phrase::new("Не принимать", "Reject"),
            Self::Warning => Phrase::new("Переспросить", "Ask first"),
            Self::Information => Phrase::new("Сообщить", "Inform"),
        }
    }
}

impl Validation {
    /// Области правила через запятую.
    pub fn area(&self) -> String {
        let ranges: Vec<String> = self.ranges.iter().map(ToString::to_string).collect();
        ranges.join(", ")
    }

    pub fn describe(&self, language: Language) -> String {
        self.criterion.describe(language)
    }

    /// Что сообщить о неподходящем значении.
    pub fn refusal(&self, language: Language) -> String {
        let alert = &self.alert;
        if !alert.is_empty() {
            let parts = [alert.title.as_str(), alert.text.as_str()];
            let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
            return parts.join(". ");
        }
        let rule = self.describe(language);
        tr!(
            language,
            "Значение не подходит проверке данных. {rule}",
            "The value does not match the data validation. {rule}"
        )
    }
}

impl Criterion {
    pub fn describe(&self, language: Language) -> String {
        match self {
            Self::Any => language.pick("Любое значение", "Any value").to_owned(),
            Self::Limits {
                quantity,
                comparison,
                first,
                second,
            } => {
                let name = quantity.title().get(language);
                let title = comparison.title().get(language).to_lowercase();
                let limit = |text: &String| validation_limit_text(text, *quantity, language);
                let first = limit(first);
                match second.as_ref().map(limit) {
                    Some(second) => tr!(
                        language,
                        "{name} {title} {first} и {second}",
                        "{name} {title} {first} and {second}"
                    ),
                    None => format!("{name} {title} {first}"),
                }
            }
            Self::List { source, .. } => {
                let source = match parse(source) {
                    Some(Expr::Text(items)) => {
                        let items: Vec<&str> = items.split(',').map(str::trim).collect();
                        items.join(", ")
                    }
                    _ => operand_text(source, language),
                };
                tr!(language, "Список: {source}", "List: {source}")
            }
            Self::Formula(text) => {
                let text = operand_text(text, language);
                tr!(language, "Формула {text}", "Formula {text}")
            }
            Self::Foreign(name) => tr!(
                language,
                "Условие «{name}», сохраняется без проверки",
                "Condition “{name}”, kept but not enforced"
            ),
        }
    }
}
