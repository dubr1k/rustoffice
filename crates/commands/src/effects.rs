//! Поля операции `set_shape_effects`.

use serde::{Deserialize, Serialize};

/// Эффекты и объём фигуры. Размеры в пунктах, ноль убирает эффект, не
/// указанное сохраняется.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShapeEffects {
    pub at: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub shadow: Option<bool>,
    /// Цвет свечения: `#RRGGBB`, имя цвета темы или `none`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub glow_size: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reflection: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub soft_edge: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bevel: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub depth: Option<f64>,
    /// Готовый вид камеры DrawingML.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub camera: Option<String>,
}
