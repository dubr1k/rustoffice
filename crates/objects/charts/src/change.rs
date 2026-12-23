//! Правка диаграммы: проверка и согласование свойств между собой.

use ro_i18n::Phrase;

use crate::{AxisLook, Chart, ChartKind, DataRange, Grouping, Labels, Scheme, Side, Trace};

pub type ChartError = Phrase;

const LONG: usize = 1000;

const TITLE: Phrase = Phrase::new(
    "название слишком длинное или содержит управляющие символы",
    "the title is too long or contains control characters",
);
const BOUNDS: Phrase = Phrase::new(
    "нижняя граница оси должна быть меньше верхней",
    "the lower axis bound must be below the upper one",
);
const SERIES: Phrase = Phrase::new(
    "ряда с таким номером в диаграмме нет",
    "the chart has no series with this number",
);
const OVERLAY: Phrase = Phrase::new(
    "вид отдельного ряда меняется только у столбцов, графика и области",
    "only column, line and area charts can mix kinds",
);
const SECOND: Phrase = Phrase::new(
    "на второй оси могут быть ряды столбцов, графика и области, хотя бы один ряд остаётся на первой",
    "column, line and area series can use the second axis, at least one series stays on the first",
);
const STOCK: Phrase = Phrase::new(
    "биржевой диаграмме нужны три или четыре ряда: цена открытия, наибольшая, наименьшая и закрытия",
    "a stock chart needs three or four series: open, high, low and close",
);
const STACK: Phrase = Phrase::new(
    "накопление есть у столбцов, полос, графика и области",
    "column, bar, line and area charts can be stacked",
);

/// Незаданные свойства остаются прежними.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct ChartChange {
    pub kind: Option<ChartKind>,
    pub grouping: Option<Grouping>,
    /// Радиус отверстия, доля радиуса круга.
    pub hole: Option<f64>,
    /// Пустая строка убирает название.
    pub title: Option<String>,
    pub legend: Option<Option<Side>>,
    pub labels: Option<Labels>,
    /// Палитра. Собственные цвета рядов и точек при этом сбрасываются.
    pub scheme: Option<Scheme>,
    pub across_title: Option<String>,
    pub up_title: Option<String>,
    pub second_title: Option<String>,
    pub grid: Option<bool>,
    /// Границы оси значений. `Some(None)` возвращает подбор по данным.
    pub low: Option<Option<f64>>,
    pub high: Option<Option<f64>>,
    pub series: Vec<SeriesChange>,
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct SeriesChange {
    /// Номер ряда с нуля.
    pub index: usize,
    pub color: Option<[u8; 3]>,
    /// Вид ряда поверх диаграммы.
    pub kind: Option<ChartKind>,
    pub is_secondary: Option<bool>,
    pub has_line: Option<bool>,
    pub has_markers: Option<bool>,
    pub is_smooth: Option<bool>,
}

fn title(text: &str) -> Result<Option<String>, ChartError> {
    let is_bad = |symbol: char| symbol.is_control() && symbol != '\n';
    match text.chars().any(is_bad) || text.chars().count() > LONG {
        true => Err(TITLE),
        false => Ok(Some(text.to_owned()).filter(|text| !text.trim().is_empty())),
    }
}

impl Chart {
    /// Диаграмма после правки. Свойства, которых у нового вида нет,
    /// возвращаются к обычным.
    pub fn changed(&self, change: &ChartChange) -> Result<Self, ChartError> {
        let mut chart = self.clone();
        if let Some(kind) = change.kind {
            chart.turn(kind);
            if chart.is_varied() != self.is_varied() {
                chart.fix_colors();
            }
        }
        if let Some(grouping) = change.grouping {
            if grouping != Grouping::Clustered && !chart.kind.stacks() {
                return Err(STACK);
            }
            chart.group(grouping);
        }
        if let Some(hole) = change.hole {
            chart.hole = match chart.kind {
                // Файл хранит целые проценты.
                ChartKind::Pie if hole > 0.0 => (hole.clamp(0.1, 0.9) * 100.0).round() / 100.0,
                _ => 0.0,
            };
        }
        if let Some(text) = &change.title {
            chart.title = title(text)?;
        }
        if let Some(legend) = change.legend {
            chart.legend = legend;
        }
        if let Some(labels) = change.labels {
            chart.labels = labels;
            chart.series.iter_mut().for_each(|own| own.labels = None);
        }
        if let Some(scheme) = change.scheme {
            chart.scheme = scheme;
            for own in &mut chart.series {
                own.color = None;
                own.colors.clear();
            }
            chart.fix_colors();
        }
        for (wanted, axis) in [
            (&change.across_title, &mut chart.across),
            (&change.up_title, &mut chart.up),
            (&change.second_title, &mut chart.second),
        ] {
            if let Some(text) = wanted {
                axis.title = title(text)?;
            }
        }
        if let Some(grid) = change.grid {
            chart.up.grid = grid;
        }
        if let Some(low) = change.low {
            chart.up.low = low;
        }
        if let Some(high) = change.high {
            chart.up.high = high;
        }
        for own in &change.series {
            chart.change_series(own)?;
        }
        chart.settle();
        chart.check()?;
        Ok(chart)
    }

    fn change_series(&mut self, change: &SeriesChange) -> Result<(), ChartError> {
        let base = self.kind;
        let series = self.series.get_mut(change.index).ok_or(SERIES)?;
        if let Some(color) = change.color {
            series.color = Some(color);
        }
        if let Some(kind) = change.kind {
            if !kind.overlays(base) {
                return Err(OVERLAY);
            }
            series.overlay = Some(kind).filter(|kind| *kind != base);
        }
        if let Some(is_secondary) = change.is_secondary {
            series.is_secondary = is_secondary;
        }
        let trace = &mut series.trace;
        trace.line = change.has_line.unwrap_or(trace.line);
        trace.marker = change.has_markers.unwrap_or(trace.marker);
        trace.smooth = change.is_smooth.unwrap_or(trace.smooth);
        Ok(())
    }

    /// Противоречия, которых в файле быть не должно.
    pub fn check(&self) -> Result<(), ChartError> {
        let bounds = |low: Option<f64>, high: Option<f64>| {
            let is_finite = low.iter().chain(&high).all(|value| value.is_finite());
            is_finite && low.zip(high).is_none_or(|(low, high)| low < high)
        };
        if !bounds(self.up.low, self.up.high) || !bounds(self.second.low, self.second.high) {
            return Err(BOUNDS);
        }
        let seconds = self.series.iter().filter(|own| own.is_secondary).count();
        let is_mixed = self.kind.overlays(self.kind);
        if seconds > 0 && (!is_mixed || seconds == self.series.len()) {
            return Err(SECOND);
        }
        if self.kind == ChartKind::Stock && !(3..=4).contains(&self.series.len()) {
            return Err(STOCK);
        }
        Ok(())
    }

    /// Записывает цвета палитры в ряды, у которых своего цвета нет. Готовый
    /// цвет одинаково покажет и программа, которая не знает о палитре.
    pub fn fix_colors(&mut self) {
        let count = self.shades();
        let color = |index| self.scheme.color(&self.accents, index, count);
        if self.is_varied() {
            let colors: Vec<_> = (0..count).map(|index| (index, color(index))).collect();
            if let Some(own) = self.series.first_mut() {
                own.color = None;
                own.colors = colors.into_iter().chain(own.colors.clone()).collect();
            }
            return;
        }
        let colors: Vec<_> = (0..self.series.len())
            .map(|index| color(self.accent(index)))
            .collect();
        for (own, color) in self.series.iter_mut().zip(colors) {
            own.color.get_or_insert(color);
        }
    }

    fn group(&mut self, grouping: Grouping) {
        self.grouping = grouping;
        let is_bar = matches!(self.kind, ChartKind::Column | ChartKind::Bar);
        // Столбцы одной стопки стоят друг на друге, а не рядом.
        self.overlap = match is_bar && grouping != Grouping::Clustered {
            true => 1.0,
            false => 0.0,
        };
    }

    /// Убирает свойства, которых у этого вида нет: файл их не сохранит.
    fn settle(&mut self) {
        let kind = self.kind;
        if kind == ChartKind::Pie {
            self.across = AxisLook::default();
            self.up = AxisLook::default();
        } else {
            self.labels.percent = false;
        }
        if !kind.has_axes() {
            self.across.title = None;
            self.up.title = None;
        }
        if !self.series.iter().any(|own| own.is_secondary) {
            self.second = AxisLook::default();
        }
        if !matches!(kind, ChartKind::Column | ChartKind::Bar) {
            self.gap = 1.5;
            self.overlap = 0.0;
        }
        self.is_percent &= !kind.is_numeric();
        for index in 0..self.series.len() {
            let own = self.kind_of(index);
            let trace = &mut self.series[index].trace;
            match own {
                ChartKind::Line | ChartKind::Scatter => {}
                ChartKind::Radar => trace.smooth = false,
                _ => *trace = Trace::default(),
            }
        }
    }

    fn turn(&mut self, kind: ChartKind) {
        if kind == self.kind {
            return;
        }
        let was = std::mem::replace(&mut self.kind, kind);
        self.group(match kind.stacks() {
            true => self.grouping,
            false => Grouping::Clustered,
        });
        if was == ChartKind::Pie {
            self.up.grid = true;
        }
        if kind != ChartKind::Pie {
            self.hole = 0.0;
        }
        self.varies = kind == ChartKind::Pie;
        for own in &mut self.series {
            own.overlay = own
                .overlay
                .filter(|over| over.overlays(kind) && *over != kind);
            own.is_secondary &= kind.overlays(kind);
            if was == ChartKind::Pie || kind == ChartKind::Pie {
                own.colors.clear();
            }
            // Подписи категорий и координаты X берутся из одних ячеек.
            if kind.is_numeric() && own.positions == DataRange::default() {
                let names = std::mem::take(&mut own.categories);
                let number = |text: &String| text.trim().replace(',', ".").parse().ok();
                let points: Vec<Option<f64>> = names.points.iter().map(number).collect();
                own.positions = DataRange {
                    formula: names.formula,
                    points,
                };
            }
            if !kind.is_numeric() && own.categories == DataRange::default() {
                let places = std::mem::take(&mut own.positions);
                let text = |value: &Option<f64>| value.map_or(String::new(), |v| v.to_string());
                own.categories = DataRange {
                    formula: places.formula,
                    points: places.points.iter().map(text).collect(),
                };
            }
            if kind == ChartKind::Bubble && own.sizes == DataRange::default() {
                own.sizes = own.values.clone();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Series;

    fn chart() -> Chart {
        let series = |values: &[f64]| Series {
            values: DataRange {
                points: values.iter().copied().map(Some).collect(),
                ..DataRange::default()
            },
            ..Series::default()
        };
        Chart {
            series: vec![series(&[1.0, 2.0]), series(&[3.0, 4.0])],
            ..Chart::default()
        }
    }

    #[test]
    fn incompatible_properties_are_dropped_or_refused() {
        let second = SeriesChange {
            index: 1,
            kind: Some(ChartKind::Line),
            is_secondary: Some(true),
            ..SeriesChange::default()
        };
        let mixed = chart()
            .changed(&ChartChange {
                series: vec![second],
                ..ChartChange::default()
            })
            .unwrap();
        assert_eq!(mixed.kind_of(1), ChartKind::Line);
        let pie = ChartChange {
            kind: Some(ChartKind::Pie),
            ..ChartChange::default()
        };
        let pie = mixed.changed(&pie).unwrap();
        assert!(
            pie.series
                .iter()
                .all(|own| own.overlay.is_none() && !own.is_secondary)
        );
        let stock = ChartChange {
            kind: Some(ChartKind::Stock),
            ..ChartChange::default()
        };
        assert!(chart().changed(&stock).is_err());
        let bounds = ChartChange {
            low: Some(Some(5.0)),
            high: Some(Some(1.0)),
            ..ChartChange::default()
        };
        assert!(chart().changed(&bounds).is_err());
    }
}
