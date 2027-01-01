//! Чтение диаграммы.

use ro_charts::{AxisLook, Chart, ChartKind, DataRange, Grouping, Labels, Series, Side, Trace};
use ro_codecs::xml::NodeId;
use ro_odf::units::color;
use ro_odf::{Look, Part, Scope, Styles};

use crate::local::Local;
use crate::{Address, KINDS};

/// Больше рядов диаграммы не показывают ни Excel, ни LibreOffice.
const MAX_SERIES: usize = 255;

struct Reader<'a> {
    part: &'a Part,
    styles: &'a Styles,
    local: Local,
    address: Address<'a>,
}

/// Читает первую диаграмму вложенного документа.
pub fn read(part: &Part, styles: &Styles, address: Address<'_>) -> Option<Chart> {
    let body = part.child(part.root(), "office:body")?;
    let chart = part.child(body, "office:chart")?;
    let node = part.child(chart, "chart:chart")?;
    let reader = Reader {
        part,
        styles,
        local: Local::read(part, node),
        address,
    };
    reader.chart(node)
}

fn words(part: &Part, node: NodeId, name: &str) -> Option<String> {
    let title = part.child(node, name)?;
    let text = part.children(title, "text:p").map(|node| part.text(node));
    let text = text.collect::<Vec<_>>().join(" ");
    Some(text.trim().to_owned()).filter(|text| !text.is_empty())
}

impl Reader<'_> {
    fn look(&self, node: NodeId) -> Look {
        let name = self.part.attribute(node, "chart:style-name");
        self.styles.look(Scope::Content, "chart", name.as_deref())
    }

    fn kind(&self, node: NodeId) -> Option<(ChartKind, bool)> {
        let class = self.part.attribute(node, "chart:class")?;
        let name = class.rsplit(':').next()?;
        if name == "bar" {
            return Some((ChartKind::Column, false));
        }
        if name == "ring" {
            return Some((ChartKind::Pie, true));
        }
        if name == "filled-radar" {
            return Some((ChartKind::Radar, false));
        }
        let known = KINDS.iter().find(|(own, _)| *own == name);
        known.map(|(_, kind)| (*kind, false))
    }

    fn chart(&self, node: NodeId) -> Option<Chart> {
        let part = self.part;
        let (kind, is_ring) = self.kind(node)?;
        let area = part.child(node, "chart:plot-area")?;
        let plot = self.look(area);
        let get = |name: &str| plot.get("chart", name);
        let is_on = |name: &str| get(name) == Some("true");
        let mut chart = Chart {
            kind: match kind {
                ChartKind::Column if is_on("chart:vertical") => ChartKind::Bar,
                kind => kind,
            },
            grouping: match (is_on("chart:percentage"), is_on("chart:stacked")) {
                (true, _) => Grouping::Percent,
                (_, true) => Grouping::Stacked,
                _ => Grouping::Clustered,
            },
            title: words(part, node, "chart:title"),
            legend: self.legend(node),
            hole: if is_ring { 0.5 } else { 0.0 },
            labels: labels(&plot).unwrap_or_default(),
            background: self.fill(node),
            ..Chart::default()
        };
        chart.is_percent = chart.grouping == Grouping::Percent;
        if let Some(wall) = part.child(area, "chart:wall") {
            chart.field = self.fill(wall);
        }
        let categories = self.axes(area, &mut chart);
        let has_lines = !matches!(kind, ChartKind::Scatter) || get("chart:lines") != Some("false");
        let mut shared = DataRange::default();
        for own in part.children(area, "chart:series").take(MAX_SERIES) {
            let mut series = self.series(own, &chart, has_lines, &mut shared);
            series.categories.clone_from(&categories);
            chart.series.push(series);
        }
        if chart.kind == ChartKind::Stock {
            swap(&mut chart.series);
        }
        chart.varies = chart.kind == ChartKind::Pie;
        (!chart.series.is_empty()).then_some(chart)
    }

    fn legend(&self, node: NodeId) -> Option<Side> {
        let legend = self.part.child(node, "chart:legend")?;
        let place = self.part.attribute(legend, "chart:legend-position");
        Some(match place.as_deref() {
            Some("start") => Side::Left,
            Some("top") => Side::Top,
            Some("bottom") => Side::Bottom,
            _ => Side::Right,
        })
    }

    /// Сплошная заливка элемента.
    fn fill(&self, node: NodeId) -> Option<[u8; 3]> {
        let look = self.look(node);
        match look.get("graphic", "draw:fill") {
            Some("solid") => look.get("graphic", "draw:fill-color").and_then(color),
            _ => None,
        }
    }

    /// Читает оси и возвращает подписи категорий.
    fn axes(&self, area: NodeId, chart: &mut Chart) -> DataRange<String> {
        let part = self.part;
        let mut categories = DataRange::default();
        // Сетки нет, пока ось не назвала её сама.
        chart.up.grid = false;
        for axis in part.children(area, "chart:axis") {
            let look = self.look(axis);
            let get = |name: &str| look.get("chart", name);
            let number = |name: &str| get(name)?.parse::<f64>().ok().filter(|own| own.is_finite());
            let own = AxisLook {
                title: words(part, axis, "chart:title"),
                low: number("chart:minimum"),
                high: number("chart:maximum"),
                grid: part.children(axis, "chart:grid").any(|grid| {
                    let class = part.attribute(grid, "chart:class");
                    class.as_deref() != Some("minor")
                }),
                is_hidden: get("chart:display-label") == Some("false")
                    && get("chart:visible") != Some("true"),
            };
            let gap = number("chart:gap-width").map(|gap| (gap / 100.0).clamp(0.0, 5.0));
            let overlap = number("chart:overlap").map(|own| (own / 100.0).clamp(-1.0, 1.0));
            let name = part.attribute(axis, "chart:name").unwrap_or_default();
            match part.attribute(axis, "chart:dimension").as_deref() {
                Some("x") => {
                    if let Some(node) = part.child(axis, "chart:categories") {
                        let place = part.attribute(node, "table:cell-range-address");
                        categories = self.texts(place.as_deref());
                    }
                    chart.across = own;
                }
                Some("y") if name.starts_with("secondary") => chart.second = own,
                Some("y") => {
                    chart.up = own;
                    chart.gap = gap.unwrap_or(chart.gap);
                    chart.overlap = overlap.unwrap_or(chart.overlap);
                }
                _ => {}
            }
        }
        categories
    }

    fn series(
        &self,
        node: NodeId,
        chart: &Chart,
        has_lines: bool,
        shared: &mut DataRange<Option<f64>>,
    ) -> Series {
        let part = self.part;
        let get = |name: &str| part.attribute(node, name);
        let look = self.look(node);
        let graphic = |name: &str| look.get("graphic", name);
        let is_drawn = matches!(
            chart.kind,
            ChartKind::Line | ChartKind::Scatter | ChartKind::Radar | ChartKind::Stock
        );
        let stroke = graphic("svg:stroke-color").and_then(color);
        let fill = graphic("draw:fill-color").and_then(color);
        let place = get("chart:label-cell-address");
        let mut series = Series {
            name: self.texts(place.as_deref()),
            values: self.numbers(get("chart:values-cell-range-address").as_deref()),
            color: if is_drawn { stroke.or(fill) } else { fill },
            labels: labels(&look),
            is_secondary: get("chart:attached-axis").as_deref() == Some("secondary-y"),
            trace: Trace {
                line: has_lines && graphic("draw:stroke") != Some("none"),
                marker: !matches!(look.get("chart", "chart:symbol-type"), None | Some("none")),
                smooth: look
                    .get("chart", "chart:interpolation")
                    .is_some_and(|own| own.contains("spline")),
            },
            ..Series::default()
        };
        if get("chart:class").is_some()
            && let Some((kind, _)) = self.kind(node)
            && kind != chart.kind
            && kind.overlays(chart.kind)
        {
            series.overlay = Some(kind);
        }
        if chart.kind.is_numeric() {
            let domains = part.children(node, "chart:domain");
            let mut domains = domains.map(|node| {
                self.numbers(part.attribute(node, "table:cell-range-address").as_deref())
            });
            if chart.kind == ChartKind::Bubble {
                // У пузырьков значения ряда — это площади, а Y и X идут в
                // областях.
                series.sizes = std::mem::take(&mut series.values);
                series.values = domains.next().unwrap_or_default();
            }
            // Общие координаты X записаны только у первого ряда.
            if let Some(own) = domains.next() {
                *shared = own;
            }
            series.positions.clone_from(shared);
        }
        let mut at = 0;
        for point in part.children(node, "chart:data-point") {
            let count = part.number(point, "chart:repeated").unwrap_or(1);
            let count = count.clamp(1, 100_000) as usize;
            let own = self.look(point);
            let own = own.get("graphic", "draw:fill-color").and_then(color);
            if let Some(own) = own.filter(|own| Some(*own) != series.color) {
                for index in at..at + count.min(1000) {
                    series.colors.insert(index, own);
                }
            }
            at += count;
        }
        series
    }

    fn formula(&self, place: Option<&str>) -> Option<String> {
        let place = place?;
        crate::local::address(place)
            .is_none()
            .then(|| (self.address)(place))?
    }

    fn texts(&self, place: Option<&str>) -> DataRange<String> {
        let cells = place.and_then(|place| self.local.at(place));
        let cells = cells.unwrap_or_default().into_iter();
        DataRange {
            formula: self.formula(place),
            points: cells.map(|(text, _)| text.clone()).collect(),
        }
    }

    fn numbers(&self, place: Option<&str>) -> DataRange<Option<f64>> {
        let cells = place.and_then(|place| self.local.at(place));
        let cells = cells.unwrap_or_default().into_iter();
        DataRange {
            formula: self.formula(place),
            points: cells.map(|(_, number)| *number).collect(),
        }
    }
}

fn labels(look: &Look) -> Option<Labels> {
    let number = look.get("chart", "chart:data-label-number");
    let text = look.get("chart", "chart:data-label-text");
    (number.is_some() || text.is_some()).then(|| Labels {
        value: matches!(number, Some("value" | "value-and-percentage")),
        percent: matches!(number, Some("percentage" | "value-and-percentage")),
        category: text == Some("true"),
    })
}

/// В OpenDocument наименьшая цена стоит перед наибольшей, в Office наоборот.
pub(crate) fn swap(series: &mut [Series]) {
    let first = series.len().saturating_sub(3);
    if series.len() >= 3 {
        series.swap(first, first + 1);
    }
}
