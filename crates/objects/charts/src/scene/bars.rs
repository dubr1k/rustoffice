//! Столбцы, полосы, графики, области и биржевые отрезки по категориям.

use super::frame::{Scales, axis};
use super::spans::spans;
use super::{Anchor, Mark, Number, Plot, Scene, label, paint, point_paint, widest};
use crate::{Axis, Chart, ChartKind, Grouping, Trace};

type Span = Option<(f64, f64)>;

/// Куда попадают категории и значения.
struct Field<'a> {
    names: &'a [String],
    area: Plot,
    slot: f64,
    is_lying: bool,
    size: f64,
    number: Number<'a>,
}

impl Field<'_> {
    fn middle(&self, index: usize) -> f64 {
        let along = self.slot * (index as f64 + 0.5);
        // Первая категория горизонтальной диаграммы находится внизу, как в Excel.
        match self.is_lying {
            true => self.area.top + self.area.height - along,
            false => self.area.left + along,
        }
    }

    fn scale(&self, axis: &Axis, value: f64) -> f64 {
        let (area, share) = (&self.area, axis.share(value).clamp(0.0, 1.0));
        match self.is_lying {
            true => area.left + area.width * share,
            false => area.top + area.height * (1.0 - share),
        }
    }
}

/// Ряды одного вида на одной оси: накопление и соседство считаются среди них.
struct Layer {
    kind: ChartKind,
    is_secondary: bool,
    series: Vec<usize>,
    spans: Vec<Vec<Span>>,
}

fn layers(chart: &Chart, count: usize) -> Vec<Layer> {
    let mut output: Vec<Layer> = Vec::new();
    // Области лежат внизу, линии сверху.
    let order = |kind| match kind {
        ChartKind::Area => 0,
        ChartKind::Column | ChartKind::Bar => 1,
        _ => 2,
    };
    for (index, series) in chart.series.iter().enumerate() {
        let kind = chart.kind_of(index);
        let is_secondary = series.is_secondary;
        let known = output
            .iter_mut()
            .find(|layer| (layer.kind, layer.is_secondary) == (kind, is_secondary));
        match known {
            Some(layer) => layer.series.push(index),
            None => output.push(Layer {
                kind,
                is_secondary,
                series: vec![index],
                spans: Vec::new(),
            }),
        }
    }
    output.sort_by_key(|layer| (order(layer.kind), layer.is_secondary));
    for layer in &mut output {
        layer.spans = spans(chart, &layer.series, count);
    }
    output
}

/// Само значение точки: в накоплении отрезок может показывать долю.
fn raw(chart: &Chart, series: usize, index: usize) -> f64 {
    let points = &chart.series[series].values.points;
    points.get(index).copied().flatten().unwrap_or(0.0)
}

/// Ось, на которую помещаются все слои.
fn around(layers: &[Layer], is_secondary: bool, look: &crate::AxisLook) -> Option<Axis> {
    let mut own = layers
        .iter()
        .filter(|layer| layer.is_secondary == is_secondary)
        .peekable();
    own.peek()?;
    let is_solid = |kind| matches!(kind, ChartKind::Column | ChartKind::Bar | ChartKind::Area);
    let own: Vec<&Layer> = own.collect();
    let from_zero = own.iter().any(|layer| is_solid(layer.kind));
    let ends = own.iter().flat_map(|layer| {
        let ends = layer.spans.iter().flatten().flatten();
        // У линий начало отсчёта не показывается, поэтому ось может
        // начинаться не с нуля.
        ends.flat_map(|(from, to)| [Some(*to), is_solid(layer.kind).then_some(*from)])
    });
    Some(axis(ends.flatten(), from_zero, look))
}

impl Scene {
    pub(super) fn categories(&mut self, chart: &Chart, plot: Plot, size: f64, number: Number) {
        let names = chart.categories();
        if names.is_empty() {
            return;
        }
        let layers = layers(chart, names.len());
        let first = around(&layers, false, &chart.up);
        let second = around(&layers, true, &chart.second);
        let Some(first) = first.or(second) else {
            return;
        };
        let is_lying = chart.kind == ChartKind::Bar;
        let is_share = chart.grouping == Grouping::Percent && !chart.is_percent;
        let percent = |value: f64| format!("{}%", number((value * 1000.0).round() / 10.0));
        let ticks: Number = if is_share { &percent } else { number };
        let mut plot = plot;
        if is_lying {
            let widest = widest(names.iter().map(String::as_str), size);
            let label = widest.min(plot.width * 0.35) + size * 0.8;
            plot.left += label;
            plot.width -= label;
        }
        let scales = Scales { first, second };
        let area = self.axes(chart, plot, &scales, size, is_lying, ticks);
        if area.width <= 0.0 || area.height <= 0.0 {
            return;
        }
        let length = if is_lying { area.height } else { area.width };
        let field = Field {
            names: &names,
            area,
            slot: length / names.len() as f64,
            is_lying,
            size,
            number,
        };
        if !chart.across.is_hidden {
            let middle = |index| field.middle(index);
            self.names(&names, &area, size, is_lying, &middle);
        }
        let mut labels = Vec::new();
        for layer in &layers {
            let axis = match layer.is_secondary {
                true => scales.second.as_ref().unwrap_or(&scales.first),
                false => &scales.first,
            };
            match layer.kind {
                ChartKind::Column | ChartKind::Bar => {
                    self.bars(chart, layer, axis, &field, &mut labels);
                }
                ChartKind::Stock => self.stock(chart, layer, axis, &field),
                kind => {
                    for (series, spans) in layer.series.iter().zip(&layer.spans) {
                        let is_area = kind == ChartKind::Area;
                        self.trace(chart, *series, is_area, spans, axis, &field, &mut labels);
                    }
                }
            }
        }
        for (at, anchor, text) in labels {
            self.text(at, size, anchor, text);
        }
    }

    fn bars(
        &mut self,
        chart: &Chart,
        layer: &Layer,
        axis: &Axis,
        field: &Field,
        labels: &mut Vec<((f64, f64), Anchor, String)>,
    ) {
        let (size, slot, is_lying) = (field.size, field.slot, field.is_lying);
        let is_stacked = chart.grouping != Grouping::Clustered;
        let lanes = if is_stacked { 1 } else { layer.series.len() };
        let overlap = if is_stacked {
            0.0
        } else {
            chart.overlap.clamp(-1.0, 1.0)
        };
        let step = 1.0 - overlap;
        let across = 1.0 + step * (lanes - 1) as f64;
        let thickness = slot / (across + chart.gap.clamp(0.0, 5.0));
        let start = (slot - thickness * across) / 2.0;
        for (order, (series, spans)) in layer.series.iter().zip(&layer.spans).enumerate() {
            let lane = if is_stacked { 0.0 } else { order as f64 };
            for (index, span) in spans.iter().enumerate() {
                let Some((from, to)) = span else { continue };
                let (a, b) = (field.scale(axis, *from), field.scale(axis, *to));
                let shift = start + thickness * step * lane;
                let along = match is_lying {
                    // Первый ряд группы тоже снизу.
                    true => field.middle(index) + slot / 2.0 - shift - thickness,
                    false => field.middle(index) - slot / 2.0 + shift,
                };
                let (low, length) = (a.min(b), (a - b).abs());
                let paint = point_paint(chart, *series, index);
                let shown = chart.series[*series].labels.unwrap_or(chart.labels);
                let name = field.names.get(index).map_or("", String::as_str);
                let text = label(shown, raw(chart, *series, index), 0.0, name, field.number);
                if !text.is_empty() {
                    let across = along + thickness / 2.0;
                    // Подпись стоит за концом столбца, а в накоплении — внутри.
                    let is_down = to < from;
                    labels.push(match (is_lying, is_stacked, is_down) {
                        (true, true, _) => ((low + length / 2.0, across), Anchor::Middle, text),
                        (true, false, false) => {
                            ((low + length + size * 0.4, across), Anchor::Start, text)
                        }
                        (true, false, true) => ((low - size * 0.4, across), Anchor::End, text),
                        (false, true, _) => ((across, low + length / 2.0), Anchor::Middle, text),
                        (false, false, false) => ((across, low - size * 0.7), Anchor::Middle, text),
                        (false, false, true) => {
                            ((across, low + length + size * 0.7), Anchor::Middle, text)
                        }
                    });
                }
                let (x, y, width, height) = match is_lying {
                    true => (low, along, length, thickness),
                    false => (along, low, thickness, length),
                };
                self.marks.push(Mark::Rect {
                    x,
                    y,
                    width,
                    height,
                    paint,
                });
            }
        }
    }

    /// График или область. Пропуск данных разрывает линию.
    #[expect(clippy::too_many_arguments, reason = "ряд, его вид, оси и подписи")]
    fn trace(
        &mut self,
        chart: &Chart,
        series: usize,
        is_area: bool,
        spans: &[Span],
        axis: &Axis,
        field: &Field,
        labels: &mut Vec<((f64, f64), Anchor, String)>,
    ) {
        let own = &chart.series[series];
        let color = paint(chart, series);
        let shown = own.labels.unwrap_or(chart.labels);
        let all: Vec<(usize, &Span)> = spans.iter().enumerate().collect();
        for piece in all.chunk_by(|a, b| a.1.is_some() == b.1.is_some()) {
            let known: Vec<(f64, f64, f64)> = piece
                .iter()
                .filter_map(|(index, span)| {
                    let (from, to) = (**span)?;
                    let y = |value| field.scale(axis, value);
                    let name = field.names.get(*index).map_or("", String::as_str);
                    let text = label(shown, raw(chart, series, *index), 0.0, name, field.number);
                    if !text.is_empty() {
                        let at = (field.middle(*index), y(to) - field.size * 0.8);
                        labels.push((at, Anchor::Middle, text));
                    }
                    Some((field.middle(*index), y(from), y(to)))
                })
                .collect();
            if known.is_empty() {
                continue;
            }
            let top: Vec<(f64, f64)> = known.iter().map(|(x, _, to)| (*x, *to)).collect();
            if is_area {
                let mut points = top;
                points.extend(known.iter().rev().map(|(x, from, _)| (*x, *from)));
                self.marks.push(Mark::Polygon {
                    points,
                    paint: color,
                });
            } else {
                self.run(&top, own.trace, color);
            }
        }
    }

    /// Ломаная или плавная линия с метками точек.
    pub(super) fn run(&mut self, points: &[(f64, f64)], trace: Trace, paint: crate::Paint) {
        if trace.marker {
            for (x, y) in points {
                self.marks.push(Mark::Dot {
                    x: *x,
                    y: *y,
                    radius: if trace.line { 2.0 } else { 3.0 },
                    paint,
                });
            }
        }
        if trace.line && points.len() > 1 {
            let points = match trace.smooth {
                true => smooth(points),
                false => points.to_vec(),
            };
            self.marks.push(Mark::Line {
                points,
                width: 2.0,
                paint,
            });
        }
    }

    /// Отрезок от наименьшей до наибольшей цены, черта закрытия справа и
    /// черта открытия слева.
    fn stock(&mut self, chart: &Chart, layer: &Layer, axis: &Axis, field: &Field) {
        let value = |series: usize, index: usize| {
            let points = &chart.series.get(series)?.values.points;
            Some(field.scale(axis, points.get(index).copied().flatten()?))
        };
        let count = layer.series.len();
        let skip = usize::from(count >= 4);
        let paint = paint(chart, layer.series.last().copied().unwrap_or(0));
        let tick = field.slot * 0.25;
        for index in 0..field.names.len() {
            let x = field.middle(index);
            let (Some(high), Some(low)) = (value(skip, index), value(skip + 1, index)) else {
                continue;
            };
            let mut line = |points| {
                self.marks.push(Mark::Line {
                    points,
                    width: 1.5,
                    paint,
                });
            };
            line(vec![(x, high), (x, low)]);
            if let Some(close) = value(skip + 2, index) {
                line(vec![(x, close), (x + tick, close)]);
            }
            if skip == 1
                && let Some(open) = value(0, index)
            {
                line(vec![(x - tick, open), (x, open)]);
            }
        }
    }
}

/// Плавная кривая через все точки, без выбросов за соседние значения.
fn smooth(points: &[(f64, f64)]) -> Vec<(f64, f64)> {
    const STEPS: usize = 12;
    let at = |index: isize| points[index.clamp(0, points.len() as isize - 1) as usize];
    let mut output = vec![points[0]];
    for index in 0..points.len() as isize - 1 {
        let (before, from, to, after) = (at(index - 1), at(index), at(index + 1), at(index + 2));
        let blend = |a: f64, b: f64, c: f64, d: f64, t: f64| {
            let (first, second) = ((c - a) / 2.0, (d - b) / 2.0);
            let (square, cube) = (t * t, t * t * t);
            let value = (2.0 * cube - 3.0 * square + 1.0) * b
                + (cube - 2.0 * square + t) * first
                + (3.0 * square - 2.0 * cube) * c
                + (cube - square) * second;
            value.clamp(b.min(c), b.max(c))
        };
        for step in 1..=STEPS {
            let t = step as f64 / STEPS as f64;
            output.push((
                blend(before.0, from.0, to.0, after.0, t),
                blend(before.1, from.1, to.1, after.1, t),
            ));
        }
    }
    output
}
