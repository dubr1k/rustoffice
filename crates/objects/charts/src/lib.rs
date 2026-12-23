//! Диаграммы для таблиц, слайдов и текстовых документов.
//!
//! Пакет знает о рядах данных и геометрии, но не о редакторах, файлах и окне.

mod axis;
mod change;
mod embedded;
mod model;
mod scene;
mod scheme;

pub use axis::Axis;
pub use change::{ChartChange, ChartError, SeriesChange};
pub use embedded::{ChartAppearance, ChartSource, DataCell};
pub use model::{AxisLook, Chart, ChartKind, DataRange, Grouping, Labels, Series, Side, Trace};
pub use scene::{Anchor, Mark, Scene};
pub use scheme::{Paint, Scheme};
