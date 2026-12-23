//! Поля операции `set_table`.

use ro_sheets::TotalKind;
use serde::{Deserialize, Serialize};

/// Итог столбца таблицы.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Total {
    None,
    Sum,
    Average,
    Count,
    CountNumbers,
    Max,
    Min,
    Deviation,
    Variance,
}

/// Имена [`Total`] в запросе.
pub(crate) const TOTAL: &[&str] = &[
    "none",
    "sum",
    "average",
    "count",
    "count_numbers",
    "max",
    "min",
    "deviation",
    "variance",
];

impl Total {
    pub(crate) fn kind(self) -> Option<TotalKind> {
        Some(match self {
            Self::None => return None,
            Self::Sum => TotalKind::Sum,
            Self::Average => TotalKind::Average,
            Self::Count => TotalKind::Count,
            Self::CountNumbers => TotalKind::Numbers,
            Self::Max => TotalKind::Max,
            Self::Min => TotalKind::Min,
            Self::Deviation => TotalKind::Deviation,
            Self::Variance => TotalKind::Variance,
        })
    }
}

/// Не указанное остаётся прежним.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TableSettings {
    /// Имя таблицы или ячейка в ней.
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Новая область вместе с заголовком и строкой итогов.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    /// Есть ли строка итогов.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub totals: Option<bool>,
    /// Заголовок столбца, для которого задают `total`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<Total>,
    /// Встроенный стиль Excel или `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub first_column: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_column: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banded_rows: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub banded_columns: Option<bool>,
}
