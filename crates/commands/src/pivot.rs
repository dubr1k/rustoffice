//! Поля операций со сводными таблицами.

use ro_sheets::{PivotForm, PivotShow, PivotTotal};
use serde::{Deserialize, Serialize};

/// Функция итога.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PivotFunction {
    Sum,
    Count,
    Average,
    Max,
    Min,
    Product,
    CountNumbers,
    Deviation,
    DeviationAll,
    Variance,
    VarianceAll,
}

pub(crate) const FUNCTIONS: &[&str] = &[
    "sum",
    "count",
    "average",
    "max",
    "min",
    "product",
    "count_numbers",
    "deviation",
    "deviation_all",
    "variance",
    "variance_all",
];

impl PivotFunction {
    const ALL: [(Self, PivotTotal); 11] = [
        (Self::Sum, PivotTotal::Sum),
        (Self::Count, PivotTotal::Count),
        (Self::Average, PivotTotal::Average),
        (Self::Max, PivotTotal::Max),
        (Self::Min, PivotTotal::Min),
        (Self::Product, PivotTotal::Product),
        (Self::CountNumbers, PivotTotal::Numbers),
        (Self::Deviation, PivotTotal::Deviation),
        (Self::DeviationAll, PivotTotal::DeviationAll),
        (Self::Variance, PivotTotal::Variance),
        (Self::VarianceAll, PivotTotal::VarianceAll),
    ];

    pub(crate) fn total(self) -> PivotTotal {
        let mut all = Self::ALL.into_iter();
        let found = all.find(|(own, _)| *own == self);
        found.map(|(_, total)| total).unwrap_or_default()
    }

    /// Имя итога в запросе и ответе.
    pub(crate) fn name(total: PivotTotal) -> &'static str {
        let place = Self::ALL.iter().position(|(_, own)| *own == total);
        place
            .and_then(|place| FUNCTIONS.get(place))
            .copied()
            .unwrap_or_default()
    }
}

/// Что показывать вместо итога.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PivotShare {
    Value,
    PercentOfTotal,
    PercentOfColumn,
    PercentOfRow,
    Index,
    PercentOf,
    DifferenceFrom,
    PercentDifferenceFrom,
    RunningTotal,
    PercentRunningTotal,
    PercentOfParentRow,
    PercentOfParentColumn,
    PercentOfParent,
    RankAscending,
    RankDescending,
}

pub(crate) const SHARES: &[&str] = &[
    "value",
    "percent_of_total",
    "percent_of_column",
    "percent_of_row",
    "index",
    "percent_of",
    "difference_from",
    "percent_difference_from",
    "running_total",
    "percent_running_total",
    "percent_of_parent_row",
    "percent_of_parent_column",
    "percent_of_parent",
    "rank_ascending",
    "rank_descending",
];

impl PivotShare {
    pub(crate) fn show(self) -> PivotShow {
        match self {
            Self::Value => PivotShow::Value,
            Self::PercentOfTotal => PivotShow::PercentOfTotal,
            Self::PercentOfColumn => PivotShow::PercentOfColumn,
            Self::PercentOfRow => PivotShow::PercentOfRow,
            Self::Index => PivotShow::Index,
            Self::PercentOf => PivotShow::Percent,
            Self::DifferenceFrom => PivotShow::Difference,
            Self::PercentDifferenceFrom => PivotShow::PercentDifference,
            Self::RunningTotal => PivotShow::RunningTotal,
            Self::PercentRunningTotal => PivotShow::PercentOfRunningTotal,
            Self::PercentOfParentRow => PivotShow::PercentOfParentRow,
            Self::PercentOfParentColumn => PivotShow::PercentOfParentColumn,
            Self::PercentOfParent => PivotShow::PercentOfParent,
            Self::RankAscending => PivotShow::RankAscending,
            Self::RankDescending => PivotShow::RankDescending,
        }
    }

    pub(crate) fn name(show: PivotShow) -> &'static str {
        match show {
            PivotShow::Value => "value",
            PivotShow::PercentOfTotal => "percent_of_total",
            PivotShow::PercentOfColumn => "percent_of_column",
            PivotShow::PercentOfRow => "percent_of_row",
            PivotShow::Index => "index",
            PivotShow::Percent => "percent_of",
            PivotShow::Difference => "difference_from",
            PivotShow::PercentDifference => "percent_difference_from",
            PivotShow::RunningTotal => "running_total",
            PivotShow::PercentOfRunningTotal => "percent_running_total",
            PivotShow::PercentOfParentRow => "percent_of_parent_row",
            PivotShow::PercentOfParentColumn => "percent_of_parent_column",
            PivotShow::PercentOfParent => "percent_of_parent",
            PivotShow::RankAscending => "rank_ascending",
            PivotShow::RankDescending => "rank_descending",
        }
    }
}

/// Значение сводной. Без функции числа складываются, остальное считается.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PivotMeasure {
    /// Заголовок столбца источника.
    pub field: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub total: Option<PivotFunction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub show: Option<PivotShare>,
    /// Поле, по которому идёт сравнение или нарастающий итог.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_field: Option<String>,
    /// Подпись значения этого поля, previous или next.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub base_item: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub number_format: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PivotLayout {
    Compact,
    Outline,
    Tabular,
}

pub(crate) const LAYOUTS: &[&str] = &["compact", "outline", "tabular"];

impl PivotLayout {
    pub(crate) fn form(self) -> PivotForm {
        match self {
            Self::Compact => PivotForm::Compact,
            Self::Outline => PivotForm::Outline,
            Self::Tabular => PivotForm::Tabular,
        }
    }

    pub(crate) fn name(form: PivotForm) -> &'static str {
        match form {
            PivotForm::Compact => "compact",
            PivotForm::Outline => "outline",
            PivotForm::Tabular => "tabular",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PivotSort {
    Ascending,
    Descending,
    /// Порядок, который задан в файле.
    Manual,
}

pub(crate) const SORTS: &[&str] = &["ascending", "descending", "manual"];

/// Новая сводная.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PivotFields {
    /// Таблица Excel или диапазон с заголовками.
    pub at: String,
    /// Левая верхняя ячейка. Без неё создаётся новый лист.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub to: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rows: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub columns: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub filters: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub values: Vec<PivotMeasure>,
    /// Несколько значений стоят друг под другом, а не рядом.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub values_on_rows: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<PivotLayout>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PivotBy {
    None,
    Label,
    /// Отрезок времени: this_month, yesterday, quarter1, month5.
    Period,
    Value,
    Top,
    Bottom,
}

pub(crate) const BY: &[&str] = &["none", "label", "period", "value", "top", "bottom"];

pub(crate) const TESTS: &[&str] = &[
    "equal",
    "not_equal",
    "begins",
    "not_begins",
    "ends",
    "not_ends",
    "contains",
    "not_contains",
    "greater",
    "at_least",
    "less",
    "at_most",
    "between",
    "not_between",
];

pub(crate) const UNITS: &[&str] = &["items", "percent", "sum"];

/// Диапазоны одной ширины, у дат — группы по `step` дней. Без границ они берутся по данным, нулевой шаг снимает
/// диапазоны.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PivotRanges {
    pub step: f64,
    /// Дата пишется как 2026-05-01.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start: Option<serde_json::Value>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end: Option<serde_json::Value>,
}

/// Ручная группа из значений поля.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PivotJoin {
    pub items: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
}

/// Отбор групп: по подписи, по итогу или первые по итогу.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PivotCondition {
    pub by: PivotBy,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub test: Option<String>,
    /// Граница или число групп. Дата пишется как 2026-05-01.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<serde_json::Value>,
    /// Вторая граница для between.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub other: Option<serde_json::Value>,
    /// Имя значения сводной, по умолчанию первое.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measure: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unit: Option<String>,
}

/// Правка сводной. Не указанное остаётся прежним.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PivotSettings {
    /// Имя сводной или ячейка в ней.
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rows: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub columns: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filters: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values: Option<Vec<PivotMeasure>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub values_on_rows: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub layout: Option<PivotLayout>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_totals: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_totals: Option<bool>,
    /// Итоги групп стоят под ними.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtotals_below: Option<bool>,
    /// Что стоит на месте пустых итогов, например 0. Пустая строка убирает.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub empty_as: Option<String>,
    /// Подписи групп занимают объединённые ячейки.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub merge_labels: Option<bool>,
    /// Подписи внешних групп стоят в каждой строке.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_labels: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub style: Option<String>,
    /// Поле, к которому относятся настройки ниже.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub field: Option<String>,
    /// Скрытые значения поля целиком, пустой список показывает все.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<Vec<String>>,
    /// Свёрнутые группы поля целиком.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub collapsed: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort: Option<PivotSort>,
    /// Имя значения, по итогам которого стоят группы.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub sort_by: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtotal: Option<bool>,
    /// Отбор групп поля `field` по условию.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<PivotCondition>,
    /// Свои функции итогов групп. Пустой список возвращает обычный итог.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub subtotals: Option<Vec<PivotFunction>>,
    /// Части дат поля `field`: years, quarters, months, days, hours,
    /// minutes, seconds. Пусто — без групп.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub group: Option<Vec<String>>,
    /// Диапазоны чисел поля `field`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ranges: Option<PivotRanges>,
    /// Собирает значения поля `field` в одну группу.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub join: Option<PivotJoin>,
    /// Разбирает группы с этими подписями. Пустой список — все.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub release: Option<Vec<String>>,
    /// Формула вычисляемого поля `field` по-английски. Пусто убирает поле.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub formula: Option<String>,
}
