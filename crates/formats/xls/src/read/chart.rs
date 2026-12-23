//! Диаграмма: вид, ряды, оси и подписи.

use std::collections::BTreeMap;

use ro_calc::Cell;
use ro_charts::{AxisLook, Chart, ChartKind, DataRange, Grouping, Labels, Series, Side, Trace};
use ro_codecs::bytes::Bytes;

use super::cells::packed;
use super::globals::Globals;
use super::tree::Node;
use crate::ids::chart::{
    AREA, AREA_FORMAT, ATTACHED_LABEL, AXIS, AXIS_LINE, AXIS_PARENT, BAR, BAR_OF_PIE, CHART,
    CHART_FORMAT, CHART_LINE, DATA_FORMAT, DATA_INDEX, FRAME, LEGEND, LINE, LINE_FORMAT, LINK,
    MARKER_FORMAT, OBJECT_LINK, PIE, RADAR, RADAR_AREA, SCATTER, SERIES, SERIES_FORMAT,
    SERIES_GROUP, SERIES_PARENT, SERIES_TEXT, TEXT, TICK, VALUE_RANGE,
};
use crate::{ids, text};

/// Предел точек одного ряда.
const MAX_POINTS: usize = 65_536;
/// Номер точки, который означает весь ряд.
const WHOLE: u16 = 0xFFFF;

/// Группа рядов одного вида.
struct Group {
    kind: ChartKind,
    grouping: Grouping,
    varies: bool,
    hole: f64,
    gap: f64,
    overlap: f64,
    labels: Labels,
    format: Option<Trace>,
    has_ranges: bool,
    is_secondary: bool,
}

/// Значения рядов, сохранённые в файле: вид данных, ряд, точка.
type Cache = BTreeMap<(u16, usize, usize), Known>;

enum Known {
    Number(f64),
    Text(String),
}

/// Диаграмма из дерева записей. `None` — вида, которого нет в модели.
pub(super) fn read(root: &Node, globals: &Globals) -> Option<Chart> {
    let node = root.child(CHART)?;
    let mut groups: BTreeMap<u16, Group> = BTreeMap::new();
    let mut chart = Chart::default();
    chart.up.grid = false;
    for parent in node.all(AXIS_PARENT) {
        let is_secondary = parent.input().u16()? == 1;
        axes(parent, is_secondary, &mut chart);
        for format in parent.all(CHART_FORMAT) {
            let mut input = format.input();
            input.skip(16)?;
            let flags = input.u16()?;
            let mut group = group(format, flags & 1 != 0)?;
            group.is_secondary = is_secondary;
            let index = groups.len() as u16;
            groups.insert(index, group);
            if let Some(legend) = format.child(LEGEND) {
                chart.legend = Some(side(legend));
            }
        }
    }
    let first = groups.values().next()?;
    chart.kind = first.kind;
    chart.grouping = first.grouping;
    chart.varies = first.varies;
    chart.hole = first.hole;
    chart.gap = first.gap;
    chart.overlap = first.overlap;
    chart.labels = first.labels;
    if first.kind == ChartKind::Line && first.has_ranges {
        chart.kind = ChartKind::Stock;
    }
    let cache = cache(root);
    // Линии тренда и погрешности записаны рядами без своей группы.
    let series = node.all(SERIES).enumerate();
    for (index, node) in series.filter(|(_, node)| node.child(SERIES_PARENT).is_none()) {
        let mut series = one(node, index, &chart, &cache, globals)?;
        let place = node.child(SERIES_GROUP).and_then(|own| own.input().u16());
        if let Some(group) = place.and_then(|place| groups.get(&place)) {
            if group.kind != first.kind {
                series.overlay = Some(group.kind);
            }
            series.is_secondary = group.is_secondary;
            if let Some(trace) = group.format {
                series.trace = trace;
            }
            if group.labels != chart.labels {
                series.labels = Some(group.labels);
            }
        }
        trace(node, &mut series);
        chart.series.push(series);
    }
    paint(&mut chart, globals);
    titles(node, &mut chart);
    if let Some(frame) = node.child(FRAME) {
        chart.background = fill(frame, globals);
    }
    (!chart.series.is_empty()).then_some(chart)
}

fn group(node: &Node, varies: bool) -> Option<Group> {
    let mut group = Group {
        kind: ChartKind::Column,
        grouping: Grouping::Clustered,
        varies,
        hole: 0.0,
        gap: 1.5,
        overlap: 0.0,
        labels: Labels::default(),
        format: None,
        has_ranges: node.all(CHART_LINE).any(|own| own.input().u16() == Some(1)),
        is_secondary: false,
    };
    let stacked = |flags: u16| match flags & 3 {
        0 => Grouping::Clustered,
        1 => Grouping::Stacked,
        _ => Grouping::Percent,
    };
    let found = node.children.iter().find_map(|own| {
        let mut input = own.input();
        match own.id {
            BAR => {
                group.overlap = f64::from(input.i16()?) / 100.0;
                group.gap = f64::from(input.u16()?) / 100.0;
                let flags = input.u16()?;
                group.grouping = stacked(flags >> 1);
                // Перекрытие записано с обратным знаком.
                group.overlap = -group.overlap;
                Some(if flags & 1 != 0 {
                    ChartKind::Bar
                } else {
                    ChartKind::Column
                })
            }
            LINE => {
                group.grouping = stacked(input.u16()?);
                Some(ChartKind::Line)
            }
            AREA => {
                group.grouping = stacked(input.u16()?);
                Some(ChartKind::Area)
            }
            PIE => {
                input.skip(2)?;
                group.hole = f64::from(input.u16()?.min(90)) / 100.0;
                Some(ChartKind::Pie)
            }
            BAR_OF_PIE => Some(ChartKind::Pie),
            SCATTER => {
                input.skip(4)?;
                Some(if input.u16()? & 1 != 0 {
                    ChartKind::Bubble
                } else {
                    ChartKind::Scatter
                })
            }
            RADAR | RADAR_AREA => Some(ChartKind::Radar),
            _ => None,
        }
    });
    group.kind = found?;
    if let Some(format) = node.child(DATA_FORMAT) {
        let mut series = Series::default();
        look(format, &mut series.trace);
        group.format = Some(series.trace);
        if let Some(labels) = format.child(ATTACHED_LABEL) {
            group.labels = labelled(labels);
        }
    }
    Some(group)
}

fn labelled(node: &Node) -> Labels {
    let flags = node.input().u16().unwrap_or(0);
    let on = |bit: u16| flags >> bit & 1 != 0;
    Labels {
        value: on(0),
        percent: on(1) || on(2),
        category: on(2) || on(4),
    }
}

fn side(node: &Node) -> Side {
    let mut input = node.input();
    match input.skip(16).and_then(|()| input.u8()) {
        Some(0) => Side::Bottom,
        Some(2) => Side::Top,
        Some(4) => Side::Left,
        _ => Side::Right,
    }
}

fn axes(parent: &Node, is_secondary: bool, chart: &mut Chart) {
    for node in parent.all(AXIS) {
        let kind = node.input().u16().unwrap_or(0);
        let axis = match (kind, is_secondary) {
            (0, false) => &mut chart.across,
            (1, false) => &mut chart.up,
            (1, true) => &mut chart.second,
            _ => continue,
        };
        axis_look(node, axis);
    }
    for node in parent.all(TEXT) {
        let Some((link, text)) = titled(node) else {
            continue;
        };
        match (link, is_secondary) {
            (2, false) => chart.up.title = Some(text),
            (2, true) => chart.second.title = Some(text),
            (3, false) => chart.across.title = Some(text),
            _ => {}
        }
    }
}

fn axis_look(node: &Node, axis: &mut AxisLook) {
    let mut lines = node.children.iter().peekable();
    while let Some(own) = lines.next() {
        if own.id != AXIS_LINE {
            continue;
        }
        let format = lines.peek().filter(|next| next.id == LINE_FORMAT);
        let is_drawn = format.is_none_or(|format| {
            let mut input = format.input();
            input.skip(4).and_then(|()| input.u16()) != Some(5)
        });
        if own.input().u16() == Some(1) {
            axis.grid = is_drawn;
        }
    }
    // Ось без подписей и линии пользователь убрал.
    let has_labels = node.child(TICK).is_none_or(|tick| {
        let mut input = tick.input();
        input.skip(2).and_then(|()| input.u8()) != Some(0)
    });
    axis.is_hidden = !has_labels;
    if let Some(range) = node.child(VALUE_RANGE) {
        let mut input = range.input();
        let limits = (input.f64(), input.f64());
        let flags = input.skip(24).and_then(|()| input.u16()).unwrap_or(3);
        axis.low = limits.0.filter(|_| flags & 1 == 0);
        axis.high = limits.1.filter(|_| flags & 2 == 0);
    }
}

/// Надпись: к чему относится и что в ней написано.
fn titled(node: &Node) -> Option<(u16, String)> {
    let link = node.child(OBJECT_LINK)?.input().u16()?;
    let mut input = node.child(SERIES_TEXT)?.input();
    input.skip(2)?;
    let text = text::short(&mut input)?;
    (!text.is_empty()).then_some((link, text))
}

fn titles(node: &Node, chart: &mut Chart) {
    let mut texts = node.all(TEXT).filter_map(titled);
    chart.title = texts.find(|(link, _)| *link == 1).map(|(_, text)| text);
}

/// Как проведён ряд: линия, точки и сглаживание.
fn look(format: &Node, trace: &mut Trace) {
    if let Some(node) = format.child(LINE_FORMAT) {
        let mut input = node.input();
        let style = input.skip(4).and_then(|()| input.u16());
        trace.line = style != Some(5);
    }
    if let Some(node) = format.child(MARKER_FORMAT) {
        let mut input = node.input();
        trace.marker = input.skip(8).and_then(|()| input.u16()) != Some(0);
    }
    if let Some(node) = format.child(SERIES_FORMAT) {
        trace.smooth = node.input().u16().is_some_and(|flags| flags & 1 != 0);
    }
}

fn color(input: &mut Bytes) -> Option<[u8; 3]> {
    let [red, green, blue, _] = input.array()?;
    Some([red, green, blue])
}

/// Даёт рядам без цвета тот, которым их рисовал старый Excel: восемь цветов
/// палитры для заливок и восемь для линий. Дальше цвет выбирает программа.
fn paint(chart: &mut Chart, globals: &Globals) {
    const FILLS: u16 = 24;
    const LINES: u16 = 32;
    let usual = |start: u16, index: usize| {
        let index = u16::try_from(index).ok().filter(|index| *index < 8)?;
        globals.palette.color(start + index)
    };
    let (kind, is_varied) = (chart.kind, chart.is_varied());
    for (index, series) in chart.series.iter_mut().enumerate() {
        let is_traced = series.overlay.unwrap_or(kind).is_traced();
        if is_varied && !is_traced {
            for point in 0..series.values.points.len() {
                if let Some(color) = usual(FILLS, point).filter(|_| series.color.is_none()) {
                    series.colors.entry(point).or_insert(color);
                }
            }
        } else if series.color.is_none() {
            series.color = usual(if is_traced { LINES } else { FILLS }, index);
        }
    }
}

/// Свой цвет линии или заливки. Автоматический выбирает программа.
fn own_color(format: &Node, prefers_line: bool) -> Option<[u8; 3]> {
    let line = || {
        let mut input = format.child(LINE_FORMAT)?.input();
        let color = color(&mut input)?;
        input.skip(4)?;
        (input.u16()? & 1 == 0).then_some(color)
    };
    let area = || {
        let mut input = format.child(AREA_FORMAT)?.input();
        let color = color(&mut input)?;
        input.skip(4)?;
        let pattern = input.u16()?;
        (input.u16()? & 1 == 0 && pattern != 0).then_some(color)
    };
    let marker = || {
        let mut input = format.child(MARKER_FORMAT)?.input();
        input.skip(4)?;
        let color = color(&mut input)?;
        input.skip(2)?;
        (input.u16()? & 1 == 0).then_some(color)
    };
    if prefers_line {
        line().or_else(marker)
    } else {
        area().or_else(line)
    }
}

fn fill(frame: &Node, globals: &Globals) -> Option<[u8; 3]> {
    let mut input = frame.child(AREA_FORMAT)?.input();
    let own = color(&mut input)?;
    input.skip(4)?;
    let (pattern, flags) = (input.u16()?, input.u16()?);
    let index = input.u16()?;
    if flags & 1 != 0 || pattern == 0 {
        return None;
    }
    Some(globals.palette.color(index).unwrap_or(own))
}

fn trace(node: &Node, series: &mut Series) {
    let kind = series.overlay;
    for format in node.all(DATA_FORMAT) {
        let Some(point) = format.input().u16() else {
            continue;
        };
        let is_line = matches!(kind, Some(ChartKind::Line)) || !series.positions.points.is_empty();
        let own = own_color(format, is_line);
        if point == WHOLE {
            look(format, &mut series.trace);
            series.color = own.or(series.color);
            if let Some(labels) = format.child(ATTACHED_LABEL) {
                series.labels = Some(labelled(labels));
            }
        } else if let Some(own) = own {
            series.colors.insert(usize::from(point), own);
        }
    }
}

fn cache(root: &Node) -> Cache {
    let mut output = Cache::new();
    let mut kind = 0;
    for node in &root.children {
        let mut input = node.input();
        if node.id == DATA_INDEX {
            kind = input.u16().unwrap_or(0);
            continue;
        }
        if !matches!(node.id, ids::NUMBER | ids::LABEL | ids::RK) {
            continue;
        }
        let Some((row, column)) = input.u16().zip(input.u16()) else {
            continue;
        };
        input.skip(2);
        let known = match node.id {
            ids::NUMBER => input.f64().map(Known::Number),
            ids::RK => input.u32().map(|raw| Known::Number(packed(raw))),
            _ => text::long(&mut input).map(Known::Text),
        };
        if let Some(known) = known {
            output.insert((kind, usize::from(column), usize::from(row)), known);
        }
    }
    output
}

fn one(
    node: &Node,
    index: usize,
    chart: &Chart,
    cache: &Cache,
    globals: &Globals,
) -> Option<Series> {
    let mut input = node.input();
    input.skip(4)?;
    let (categories, values) = (input.u16()?, input.u16()?);
    let count = usize::from(values.max(categories)).min(MAX_POINTS);
    let mut series = Series {
        origin: None,
        ..Series::default()
    };
    let number = |kind: u16, point: usize| match cache.get(&(kind, index, point)) {
        Some(Known::Number(value)) => Some(*value),
        _ => None,
    };
    let numbers = |kind: u16| (0..count).map(|point| number(kind, point)).collect();
    let mut links = node.children.iter().peekable();
    while let Some(own) = links.next() {
        if own.id != LINK {
            continue;
        }
        let mut input = own.input();
        let [role, _] = input.array()?;
        input.skip(4)?;
        let size = usize::from(input.u16()?);
        let tokens = input.take(size)?;
        let formula = match tokens {
            [] => None,
            _ => globals
                .links
                .tokens(tokens, input.rest(), Cell::default(), false)
                .text(),
        };
        match role {
            0 => {
                let next = links.peek().filter(|next| next.id == SERIES_TEXT);
                let name = next.and_then(|next| {
                    let mut input = next.input();
                    input.skip(2)?;
                    text::short(&mut input)
                });
                series.name = DataRange {
                    formula,
                    points: name.into_iter().collect(),
                };
            }
            1 => {
                series.values = DataRange {
                    formula,
                    points: numbers(1),
                };
            }
            2 if chart.kind.is_numeric() => {
                series.positions = DataRange {
                    formula,
                    points: numbers(2),
                };
            }
            2 if formula.is_some() => {
                let point = |point: usize| match cache.get(&(2, index, point)) {
                    Some(Known::Text(text)) => text.clone(),
                    Some(Known::Number(value)) => value.to_string(),
                    None => String::new(),
                };
                series.categories = DataRange {
                    formula,
                    points: (0..count).map(point).collect(),
                };
            }
            3 if chart.kind == ChartKind::Bubble => {
                series.sizes = DataRange {
                    formula,
                    points: numbers(3),
                };
            }
            _ => {}
        }
    }
    Some(series)
}
