//! Поля операции `set_print`.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Orientation {
    Portrait,
    Landscape,
}

pub(crate) const ORIENTATION: &[&str] = &["portrait", "landscape"];

/// По каким направлениям таблица стоит посередине листа.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Centering {
    None,
    Horizontal,
    Vertical,
    Both,
}

pub(crate) const CENTERING: &[&str] = &["none", "horizontal", "vertical", "both"];

/// Куда идут страницы сначала.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageOrder {
    Down,
    Across,
}

pub(crate) const PAGE_ORDER: &[&str] = &["down", "across"];

/// Параметры печати листа. Не указанные остаются прежними, пустая строка
/// убирает область, повтор, разрывы или колонтитул.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PrintEdit {
    pub at: String,
    /// Области через запятую: `A1:F40,H1:K20`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub area: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub paper: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub orientation: Option<Orientation>,
    /// Проценты.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scale: Option<u32>,
    /// Уместить в столько страниц. Без одного из чисел второе не ограничено.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_wide: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fit_tall: Option<u32>,
    /// Поля и расстояния до колонтитулов в пунктах.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_left: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_right: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_top: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub margin_bottom: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header_distance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer_distance: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub center: Option<Centering>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub gridlines: Option<bool>,
    /// Буквы столбцов и номера строк.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub headings: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub order: Option<PageOrder>,
    /// Колонтитулы с кодами Excel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub header: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<String>,
    /// `1:2`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_rows: Option<String>,
    /// `A:B`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub repeat_columns: Option<String>,
    /// Строки, с которых начинается новая страница: `21,45`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_breaks: Option<String>,
    /// Столбцы, с которых начинается новая страница: `F,K`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_breaks: Option<String>,
}
