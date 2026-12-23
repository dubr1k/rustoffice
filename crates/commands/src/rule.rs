//! Поля операции `conditional_format`.

use serde::{Deserialize, Serialize};

/// Когда правило выделяет ячейку.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum When {
    Greater,
    Less,
    GreaterOrEqual,
    LessOrEqual,
    Equal,
    NotEqual,
    Between,
    NotBetween,
    Contains,
    NotContains,
    Begins,
    Ends,
    Blank,
    NotBlank,
    Error,
    NotError,
    Duplicate,
    Unique,
    Top,
    Bottom,
    TopPercent,
    BottomPercent,
    AboveAverage,
    BelowAverage,
    Date,
    Formula,
    ColorScale,
    DataBar,
    Icons,
}

/// Имена [`When`] в запросе.
pub(crate) const WHEN: &[&str] = &[
    "greater",
    "less",
    "greater_or_equal",
    "less_or_equal",
    "equal",
    "not_equal",
    "between",
    "not_between",
    "contains",
    "not_contains",
    "begins",
    "ends",
    "blank",
    "not_blank",
    "error",
    "not_error",
    "duplicate",
    "unique",
    "top",
    "bottom",
    "top_percent",
    "bottom_percent",
    "above_average",
    "below_average",
    "date",
    "formula",
    "color_scale",
    "data_bar",
    "icons",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DatePeriod {
    Yesterday,
    Today,
    Tomorrow,
    #[serde(rename = "last_7_days")]
    LastSevenDays,
    LastWeek,
    ThisWeek,
    NextWeek,
    LastMonth,
    ThisMonth,
    NextMonth,
}

pub(crate) const PERIODS: &[&str] = &[
    "yesterday",
    "today",
    "tomorrow",
    "last_7_days",
    "last_week",
    "this_week",
    "next_week",
    "last_month",
    "this_month",
    "next_month",
];

/// Правило условного форматирования. Без `rule` создаётся новое, с ним
/// меняются только названные поля.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RuleEdit {
    pub at: String,
    /// Номер правила листа с единицы.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rule: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<When>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value2: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub count: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub period: Option<DatePeriod>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub low_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub middle_color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub high_color: Option<String>,
    /// Набор значков под именем из файла: `3Arrows`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icons: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reverse: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hide_value: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fill: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bold: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub italic: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub underline: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub strike: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stop: Option<bool>,
    /// Место среди правил листа с единицы: первое важнее.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub priority: Option<usize>,
}
