//! Диаграмма OpenDocument — вложенный документ со своей таблицей данных.
//! Он одинаков в таблицах, слайдах и тексте.

mod local;
mod read;
mod write;

pub use read::read;
pub use write::{write, write_for_sheet};

/// Перевод адреса ячеек. У слайдов и текста ячеек нет: всегда `None`.
pub type Address<'a> = &'a dyn Fn(&str) -> Option<String>;

/// Имя таблицы с копией данных внутри диаграммы.
const LOCAL: &str = "local-table";

const KINDS: [(&str, ro_charts::ChartKind); 7] = [
    ("line", ro_charts::ChartKind::Line),
    ("area", ro_charts::ChartKind::Area),
    ("circle", ro_charts::ChartKind::Pie),
    ("scatter", ro_charts::ChartKind::Scatter),
    ("bubble", ro_charts::ChartKind::Bubble),
    ("radar", ro_charts::ChartKind::Radar),
    ("stock", ro_charts::ChartKind::Stock),
];
