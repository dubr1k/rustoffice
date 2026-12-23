//! Чтение вида диаграммы.

use std::collections::BTreeMap;

use ro_charts::{AxisLook, Chart, ChartKind, Grouping, Labels, Scheme, Series, Side, Trace};
use ro_codecs::Limits;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::points::{MAX_POINTS, numbers, texts};
use crate::Palette;

const NEW_STYLE: &str = "http://schemas.microsoft.com/office/drawing/2007/8/2/chart";

/// График внутри диаграммы: столбцы, линия поверх них и так далее.
pub(super) struct Plot {
    pub node: NodeId,
    pub kind: ChartKind,
    /// Оси по их номерам: категорий и значений.
    pub axes: Vec<String>,
}

pub(super) fn plot_area(tree: &XmlTree) -> Option<NodeId> {
    let chart = tree.child(tree.root(), ns::CHART, "chart")?;
    tree.child(chart, ns::CHART, "plotArea")
}

/// Все графики. Второе значение — нет ли среди них неизвестных.
pub(super) fn plots(tree: &XmlTree, area: NodeId) -> (Vec<Plot>, bool) {
    let mut output = Vec::new();
    let mut is_whole = true;
    let nodes = tree.elements(area);
    for node in nodes.filter(|node| tree.local_name(*node).ends_with("Chart")) {
        let Some(kind) = kind(tree, node) else {
            is_whole = false;
            continue;
        };
        let axes = tree.children_named(node, ns::CHART, "axId");
        let axes = axes.filter_map(|node| Some(tree.attribute(node, "val")?.into_owned()));
        output.push(Plot {
            node,
            kind,
            axes: axes.collect(),
        });
    }
    (output, is_whole)
}

/// Показаны ли все графики, то есть можно ли менять вид и состав рядов.
pub fn is_editable(tree: &XmlTree) -> bool {
    let Some(area) = plot_area(tree) else {
        return false;
    };
    let (plots, is_whole) = plots(tree, area);
    let Some(first) = plots.first() else {
        return false;
    };
    let base = first.kind;
    is_whole && plots[1..].iter().all(|plot| plot.kind.overlays(base))
}

/// Диаграмма из записи, которая ещё не лежит в файле.
pub fn parse(bytes: &[u8], palette: &Palette, limits: &Limits) -> Option<Chart> {
    read(&XmlTree::parse("chart", bytes, limits).ok()?, palette)
}

pub fn read(tree: &XmlTree, palette: &Palette) -> Option<Chart> {
    let root = tree.root();
    let chart = tree.child(root, ns::CHART, "chart")?;
    let area = plot_area(tree)?;
    let (plots, _) = plots(tree, area);
    let base = plots.first()?;
    let (kind, plot) = (base.kind, base.node);
    let grouping = match value(tree, plot, "grouping").as_deref() {
        Some("stacked") => Grouping::Stacked,
        Some("percentStacked") => Grouping::Percent,
        _ => Grouping::Clustered,
    };
    let is_on = |name: &str| flag(tree, plot, name) == Some(true);
    let hole = match tree.local_name(plot) {
        "doughnutChart" => value(tree, plot, "holeSize").and_then(|size| size.parse().ok()),
        _ => Some(0.0),
    };
    let format = tree
        .descendants_named(plot, ns::CHART, "val")
        .find_map(|node| tree.descendants_named(node, ns::CHART, "formatCode").next());
    let share = |name: &str| value(tree, plot, name)?.parse::<f64>().ok();
    let (scheme, tone) = scheme(tree);
    let fill = |node: NodeId| {
        let look = tree.child(node, ns::CHART, "spPr")?;
        palette.solid(tree, look)
    };
    let axes: Vec<NodeId> = tree
        .elements(area)
        .filter(|node| tree.local_name(*node).ends_with("Ax"))
        .collect();
    let axis = |plot: &Plot, order: usize| {
        let id = plot.axes.get(order)?;
        let mut axes = axes.iter().copied();
        axes.find(|node| value(tree, *node, "axId").as_ref() == Some(id))
    };
    let look = |node: Option<NodeId>| node.map(|node| axis_look(tree, node)).unwrap_or_default();
    let values = base.axes.get(1);
    let mut series: Vec<Series> = Vec::new();
    let mut second = AxisLook::default();
    let mut number = 0;
    for own in &plots {
        let is_shown = own.node == plot || own.kind.overlays(kind);
        let is_secondary = own.kind.overlays(kind) && own.axes.get(1) != values;
        if is_secondary && is_shown {
            second = look(axis(own, 1));
        }
        for node in tree.children_named(own.node, ns::CHART, "ser") {
            if is_shown {
                series.push(Series {
                    overlay: Some(own.kind).filter(|other| *other != kind),
                    is_secondary,
                    origin: Some(number),
                    accent: value(tree, node, "idx").and_then(|own| own.parse().ok()),
                    ..read_series(tree, node, own, palette)
                });
            }
            number += 1;
        }
    }
    // Ряды показаны в том порядке, в каком их поставил автор.
    if plots.len() > 1 {
        let order = |series: &Series| {
            let node = source(tree, area, series.origin?)?;
            value(tree, node, "order")?.parse::<u32>().ok()
        };
        series.sort_by_cached_key(order);
    }
    Some(Chart {
        labels: labels(tree, plot).unwrap_or_default(),
        varies: is_on("varyColors"),
        hole: hole.unwrap_or(50.0) / 100.0,
        is_percent: format.is_some_and(|node| tree.text(node).contains('%')),
        kind,
        grouping,
        title: tree
            .child(chart, ns::CHART, "title")
            .and_then(|node| title(tree, node)),
        series,
        legend: tree
            .child(chart, ns::CHART, "legend")
            .map(|node| side(tree, node)),
        across: look(axis(base, 0)),
        up: look(axis(base, 1)),
        second,
        gap: share("gapWidth").unwrap_or(150.0) / 100.0,
        overlap: share("overlap").unwrap_or(0.0) / 100.0,
        scheme,
        accents: palette.accents(),
        background: fill(root).or(tone.background),
        field: fill(area).or(tone.field),
        // Надписи осей занимают больше всего места, их цвет важнее общего.
        ink: [axis(base, 0), axis(base, 1), Some(root)]
            .into_iter()
            .flatten()
            .find_map(|owner| {
                let node = tree.child(owner, ns::CHART, "txPr")?;
                let mut all = tree.descendants_named(node, ns::DRAWING, "defRPr");
                palette.solid(tree, all.next()?)
            }),
    })
}

/// Ряд по его номеру среди всех рядов файла.
pub(super) fn source(tree: &XmlTree, area: NodeId, origin: usize) -> Option<NodeId> {
    let (plots, _) = plots(tree, area);
    let mut all = plots
        .iter()
        .flat_map(|plot| tree.children_named(plot.node, ns::CHART, "ser"));
    all.nth(origin)
}

fn kind(tree: &XmlTree, node: NodeId) -> Option<ChartKind> {
    Some(match tree.local_name(node) {
        "barChart" | "bar3DChart" => match value(tree, node, "barDir").as_deref() {
            Some("bar") => ChartKind::Bar,
            _ => ChartKind::Column,
        },
        "lineChart" | "line3DChart" => ChartKind::Line,
        "areaChart" | "area3DChart" => ChartKind::Area,
        "pieChart" | "pie3DChart" | "doughnutChart" => ChartKind::Pie,
        "scatterChart" => ChartKind::Scatter,
        "bubbleChart" => ChartKind::Bubble,
        "radarChart" => ChartKind::Radar,
        "stockChart" => ChartKind::Stock,
        _ => return None,
    })
}

fn is_true(value: &str) -> bool {
    matches!(value, "1" | "true")
}

/// Переключатель. Без значения он включён.
fn flag(tree: &XmlTree, node: NodeId, name: &str) -> Option<bool> {
    let child = tree.child(node, ns::CHART, name)?;
    let value = tree.attribute(child, "val");
    Some(value.is_none_or(|value| is_true(&value)))
}

pub(super) fn value(tree: &XmlTree, node: NodeId, name: &str) -> Option<String> {
    let child = tree.child(node, ns::CHART, name)?;
    tree.attribute(child, "val").map(|value| value.into_owned())
}

/// Текст названия. Абзацы разделены переводом строки.
fn title(tree: &XmlTree, node: NodeId) -> Option<String> {
    let paragraphs = tree.descendants_named(node, ns::DRAWING, "p");
    let lines: Vec<String> = paragraphs
        .map(|line| {
            let texts = tree.descendants_named(line, ns::DRAWING, "t");
            texts.map(|text| tree.text(text)).collect()
        })
        .collect();
    let mut text = lines.join("\n");
    if text.is_empty() {
        // Название может ссылаться на ячейку.
        let cached = tree.descendants_named(node, ns::CHART, "v");
        text = cached.map(|node| tree.text(node)).collect();
    }
    Some(text).filter(|text| !text.trim().is_empty())
}

fn side(tree: &XmlTree, legend: NodeId) -> Side {
    match value(tree, legend, "legendPos").as_deref() {
        Some("l") => Side::Left,
        Some("t") => Side::Top,
        Some("b") => Side::Bottom,
        _ => Side::Right,
    }
}

fn axis_look(tree: &XmlTree, node: NodeId) -> AxisLook {
    let scaling = tree.child(node, ns::CHART, "scaling");
    let bound = |name: &str| value(tree, scaling?, name)?.parse::<f64>().ok();
    let bound = |name: &str| bound(name).filter(|value| value.is_finite());
    AxisLook {
        title: tree
            .child(node, ns::CHART, "title")
            .and_then(|node| title(tree, node)),
        low: bound("min"),
        high: bound("max"),
        grid: tree.child(node, ns::CHART, "majorGridlines").is_some(),
        is_hidden: flag(tree, node, "delete") == Some(true)
            || value(tree, node, "tickLblPos").as_deref() == Some("none"),
    }
}

/// Фон, который задаёт номер стиля.
#[derive(Default)]
struct Tone {
    background: Option<[u8; 3]>,
    field: Option<[u8; 3]>,
}

/// Готовый стиль Office: номер от 1 до 48 задаёт палитру и фон.
fn scheme(tree: &XmlTree) -> (Scheme, Tone) {
    let root = tree.root();
    let old = value(tree, root, "style").and_then(|value| value.parse::<u32>().ok());
    let new = || {
        let node = tree.descendants_named(root, NEW_STYLE, "style").next()?;
        let value: u32 = tree.attribute(node, "val")?.parse().ok()?;
        value.checked_sub(100)
    };
    let style = old.or_else(new).filter(|style| (1..=48).contains(style));
    let style = style.unwrap_or(2);
    let scheme = match (style - 1) % 8 {
        0 => Scheme::Gray,
        1 => Scheme::Colorful,
        accent => Scheme::Shades(accent as u8 - 2),
    };
    let tone = match style {
        33..=40 => Tone {
            field: Some([0xD9; 3]),
            ..Tone::default()
        },
        41..=48 => Tone {
            background: Some([0x1A; 3]),
            field: Some([0x33; 3]),
        },
        _ => Tone::default(),
    };
    (scheme, tone)
}

/// Подписи точек из `dLbls`. `None` — о них ничего не сказано.
fn labels(tree: &XmlTree, node: NodeId) -> Option<Labels> {
    let node = tree.child(node, ns::CHART, "dLbls")?;
    let is_on = |name: &str| flag(tree, node, name) == Some(true);
    Some(match is_on("delete") {
        true => Labels::default(),
        false => Labels {
            value: is_on("showVal"),
            percent: is_on("showPercent"),
            category: is_on("showCatName"),
        },
    })
}

/// Цвета отдельных точек ряда.
fn point_colors(tree: &XmlTree, node: NodeId, palette: &Palette) -> BTreeMap<usize, [u8; 3]> {
    let points = tree.children_named(node, ns::CHART, "dPt");
    let points = points.filter_map(|point| {
        let index = value(tree, point, "idx")?.parse().ok()?;
        let look = tree.child(point, ns::CHART, "spPr")?;
        Some((index, palette.solid(tree, look)?))
    });
    points.take(MAX_POINTS).collect()
}

fn read_series(tree: &XmlTree, node: NodeId, plot: &Plot, palette: &Palette) -> Series {
    let of = |name: &str| tree.child(node, ns::CHART, name);
    let texts = |name: &str| of(name).map(|node| texts(tree, node)).unwrap_or_default();
    let numbers = |name: &str| of(name).map(|node| numbers(tree, node));
    Series {
        name: texts("tx"),
        categories: texts("cat"),
        positions: numbers("xVal").unwrap_or_default(),
        values: numbers("val")
            .or_else(|| numbers("yVal"))
            .unwrap_or_default(),
        sizes: numbers("bubbleSize").unwrap_or_default(),
        color: color(tree, node, plot.kind, palette),
        colors: point_colors(tree, node, palette),
        labels: labels(tree, node),
        trace: trace(tree, node, plot),
        ..Series::default()
    }
}

/// Видны ли линия и метки ряда.
fn trace(tree: &XmlTree, node: NodeId, plot: &Plot) -> Trace {
    if !matches!(
        plot.kind,
        ChartKind::Line | ChartKind::Scatter | ChartKind::Radar
    ) {
        return Trace::default();
    }
    let outline = tree
        .child(node, ns::CHART, "spPr")
        .and_then(|look| tree.child(look, ns::DRAWING, "ln"));
    let has_no_line = outline.is_some_and(|line| tree.child(line, ns::DRAWING, "noFill").is_some());
    let symbol = tree
        .child(node, ns::CHART, "marker")
        .and_then(|marker| value(tree, marker, "symbol"));
    let style = value(tree, plot.node, "radarStyle");
    let has_markers = match symbol.as_deref() {
        Some(symbol) => symbol != "none",
        // Простая лепестковая диаграмма рисуется без меток.
        None => plot.kind != ChartKind::Radar || style.as_deref() == Some("marker"),
    };
    Trace {
        line: !has_no_line,
        marker: has_markers,
        smooth: flag(tree, node, "smooth") == Some(true),
    }
}

/// Цвет ряда. У графика его задаёт линия, у точек без линии — маркер.
fn color(tree: &XmlTree, node: NodeId, kind: ChartKind, palette: &Palette) -> Option<[u8; 3]> {
    let shape = tree.child(node, ns::CHART, "spPr");
    let fill = || palette.solid(tree, shape?);
    let is_line = matches!(
        kind,
        ChartKind::Line | ChartKind::Scatter | ChartKind::Radar | ChartKind::Stock
    );
    if !is_line {
        return fill();
    }
    let line = || palette.solid(tree, tree.child(shape?, ns::DRAWING, "ln")?);
    let marker = || {
        let marker = tree.child(node, ns::CHART, "marker")?;
        palette.solid(tree, tree.child(marker, ns::CHART, "spPr")?)
    };
    line().or_else(marker).or_else(fill)
}
