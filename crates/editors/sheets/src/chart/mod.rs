//! Диаграммы листа: место, данные и правка.

mod edit;
mod pivot;
mod source;

use std::sync::Arc;

use ro_calc::{Cell, CellKey, Formula, FormulaKind, Value};
use ro_charts::{Chart, DataRange};
use ro_i18n::Language;

use crate::{PivotId, Workbook};
use pivot::PivotMap;

pub use edit::ChartEdit;
pub use pivot::SourcePoint;
pub use source::SeriesIn;

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    Default,
    serde::Serialize,
    serde::Deserialize,
)]
pub struct ChartId(pub u32);

/// Угол объекта: ячейка и отступ внутри неё в пунктах.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Corner {
    pub cell: Cell,
    pub x: f64,
    pub y: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum ChartAnchor {
    /// Объект растягивается вместе с ячейками.
    Cells { from: Corner, to: Corner },
    /// Размер в пунктах не зависит от ячеек.
    Sized {
        from: Corner,
        width: f64,
        height: f64,
    },
}

/// Что происходит с объектом, когда меняются строки и столбцы под ним.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Placement {
    /// Двигается и растягивается вместе с ячейками.
    #[default]
    MoveAndSize,
    Move,
    /// Остаётся на месте.
    Fixed,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct ChartObject {
    pub id: ChartId,
    pub name: String,
    pub anchor: ChartAnchor,
    pub placement: Placement,
    pub chart: Chart,
    /// Сводная, по которой построена диаграмма.
    pub pivot: Option<PivotId>,
    /// Хранилище исходного описания, известное адаптеру формата.
    pub origin: Option<Arc<str>>,
    /// Номер привязки в исходном файле.
    pub place: Option<usize>,
}

/// Предел точек одного ряда, чтобы ссылка на весь столбец не заняла память.
const MAX_POINTS: u64 = 100_000;

impl Workbook {
    /// Заново читает точки диаграмм из ячеек. Ряд, чей источник недоступен,
    /// сохраняет прежние точки.
    pub fn refresh_charts(&mut self) {
        let language = self.book.environment.language;
        let maps = self.pivot_maps();
        let mut layouts = std::mem::take(&mut self.layouts);
        for layout in &mut layouts {
            let home = CellKey::new(layout.id, Cell::default());
            for (series, pivot) in layout.charts.iter_mut().flat_map(|object| {
                let pivot = object.pivot;
                object.chart.series.iter_mut().map(move |own| (own, pivot))
            }) {
                let home = (home, pivot.and_then(|id| maps.get(&id)));
                let number = |value: &Value| match value {
                    Value::Number(number) => Some(*number),
                    Value::Bool(flag) => Some(f64::from(u8::from(*flag))),
                    _ => None,
                };
                self.refresh(&mut series.values, home, |_, value| number(value));
                self.refresh(&mut series.positions, home, |_, value| number(value));
                self.refresh(&mut series.sizes, home, |_, value| number(value));
                self.refresh(&mut series.categories, home, |point, value| {
                    self.point_label(point, value, language)
                });
                self.refresh(&mut series.name, home, |point, value| {
                    self.point_label(point, value, language)
                });
            }
        }
        self.layouts = layouts;
    }

    fn point_label(&self, point: &SourcePoint, value: &Value, language: Language) -> String {
        let own = point.label.clone();
        own.unwrap_or_else(|| self.label(point.key, value, language))
    }

    /// Подпись показывается так же, как ячейка, из которой она взята.
    fn label(&self, key: CellKey, value: &Value, language: Language) -> String {
        let date_1904 = self.book.settings.date_1904;
        self.format(key)
            .number
            .render_on(value, language, date_1904, self.book.environment.platform)
            .text
    }

    fn refresh<T>(
        &self,
        data: &mut DataRange<T>,
        (home, map): (CellKey, Option<&PivotMap>),
        convert: impl Fn(&SourcePoint, &Value) -> T,
    ) {
        let Some(text) = &data.formula else { return };
        // Источник исчез или находится в другой книге: прежние точки остаются.
        let Some(points) = self.points_in(map, text, home) else {
            return;
        };
        data.points = points
            .iter()
            .map(|point| convert(point, &self.book.value(point.key)))
            .collect();
    }

    /// Ячейки, на которые ссылается диаграмма, в порядке точек.
    pub fn source_cells(&self, formula: &str, home: CellKey) -> Option<Vec<CellKey>> {
        let text = format!("={formula}");
        let formula = Formula::parse(&text, Language::English, FormulaKind::Dynamic, home.cell);
        let areas = self.book.areas(&formula.ok()?, home)?;
        let count: u64 = areas
            .iter()
            .map(|area| u64::from(area.range.rows()) * u64::from(area.range.columns()))
            .sum();
        if count > MAX_POINTS {
            return None;
        }
        let cells = areas.iter().flat_map(|area| {
            let sheet = area.sheet;
            area.range
                .cells()
                .map(move |cell| CellKey::new(sheet, cell))
        });
        Some(cells.collect())
    }

    /// Подпись ячейки на диаграмме: тот же текст, что и на листе.
    pub fn source_label(&self, key: CellKey) -> String {
        self.label(key, &self.book.value(key), self.book.environment.language)
    }
}
