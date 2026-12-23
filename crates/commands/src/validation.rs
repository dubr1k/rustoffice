//! Поля операции `set_validation`.

use serde::{Deserialize, Serialize};

/// Что можно ввести в ячейку.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Allow {
    List,
    Whole,
    Decimal,
    Date,
    Time,
    Length,
    Formula,
    Any,
}

/// Имена [`Allow`] в запросе.
pub(crate) const ALLOW: &[&str] = &[
    "list", "whole", "decimal", "date", "time", "length", "formula", "any",
];

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Compare {
    #[default]
    Between,
    NotBetween,
    Equal,
    NotEqual,
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
}

pub(crate) const COMPARE: &[&str] = &[
    "between",
    "not_between",
    "equal",
    "not_equal",
    "greater",
    "less",
    "greater_or_equal",
    "less_or_equal",
];

/// Что делать с неподходящим значением.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OnError {
    #[default]
    Stop,
    Warn,
    Inform,
    /// Принимать молча.
    Ignore,
}

pub(crate) const ON_ERROR: &[&str] = &["stop", "warn", "inform", "ignore"];

/// Проверка данных. Заменяет прежнюю на этих ячейках целиком.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ValidationEdit {
    pub at: String,
    pub allow: Allow,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compare: Option<Compare>,
    /// Граница, формула или источник списка.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value2: Option<String>,
    /// Варианты списка.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allow_blank: Option<bool>,
    /// Кнопка со списком в ячейке.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub arrow: Option<bool>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prompt_title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub prompt: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub on_error: Option<OnError>,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error_title: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub error: String,
}
