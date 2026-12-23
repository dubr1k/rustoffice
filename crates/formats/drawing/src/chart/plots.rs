//! Запись графиков: ряды одного вида на одних осях собраны вместе.

use ro_charts::{Chart, ChartKind, Grouping, Labels};
use ro_codecs::xml::{NodeId, XmlTree};

use super::axes::Ids;
use super::parts::{Pen, kept};
use super::read::plots;
use super::series::{Known, Order, dots, xml};

/// Диаграмма, которую правят.
pub(super) struct Before<'a> {
    pub tree: &'a XmlTree,
    pub area: NodeId,
    pub chart: &'a Chart,
}

fn element(chart: &Chart, kind: ChartKind) -> &'static str {
    match kind {
        ChartKind::Column | ChartKind::Bar => "barChart",
        ChartKind::Line => "lineChart",
        ChartKind::Area => "areaChart",
        ChartKind::Pie if chart.hole > 0.0 => "doughnutChart",
        ChartKind::Pie => "pieChart",
        ChartKind::Scatter => "scatterChart",
        ChartKind::Bubble => "bubbleChart",
        ChartKind::Radar => "radarChart",
        ChartKind::Stock => "stockChart",
    }
}

/// Записи графиков в порядке появления их рядов. Основной вид идёт первым:
/// по нему диаграмму узнают при чтении.
pub(super) fn all(pen: &Pen, chart: &Chart, ids: &Ids, before: Option<&Before>) -> String {
    let mut groups: Vec<(ChartKind, bool, Vec<usize>)> = Vec::new();
    for (index, series) in chart.series.iter().enumerate() {
        let key = (chart.kind_of(index), series.is_secondary);
        match groups.iter_mut().find(|group| (group.0, group.1) == key) {
            Some(group) => group.2.push(index),
            None => groups.push((key.0, key.1, vec![index])),
        }
    }
    groups.sort_by_key(|(kind, is_secondary, _)| (*kind != chart.kind, *is_secondary));
    if groups.is_empty() {
        groups.push((chart.kind, false, Vec::new()));
    }
    // Номер ряда — это и цвет в палитре: при правке он остаётся прежним.
    let taken = chart
        .series
        .iter()
        .filter_map(|own| own.accent.max(own.origin));
    let taken = taken.max();
    let mut fresh = taken.map_or(0, |last| last + 1);
    let mut numbers: Vec<usize> = Vec::new();
    for series in &chart.series {
        numbers.push(series.accent.or(series.origin).unwrap_or_else(|| {
            fresh += 1;
            fresh - 1
        }));
    }
    let known = before.map(|before| (before, plots(before.tree, before.area).0));
    let mut output = String::new();
    for (kind, is_secondary, series) in groups {
        let mut inner = String::new();
        for index in series {
            let own = &chart.series[index];
            let old = known.as_ref().and_then(|(before, _)| {
                let old = before.chart.series.iter();
                let mut old = old.enumerate();
                let (at, old) =
                    old.find(|(_, old)| old.origin.is_some() && old.origin == own.origin)?;
                Some(Known {
                    tree: before.tree,
                    node: super::read::source(before.tree, before.area, old.origin?)?,
                    series: old,
                    kind: before.chart.kind_of(at),
                })
            });
            let place = Order {
                index: numbers[index],
                order: index,
            };
            inner += &xml(pen, chart, own, kind, &place, old);
        }
        let name = element(chart, kind);
        // Прежние мелочи этого же графика: угол круга, линии между точками.
        let same = known.as_ref().and_then(|(before, plots)| {
            let mut plots = plots.iter();
            let node = plots
                .find(|plot| before.tree.local_name(plot.node) == name)?
                .node;
            Some((before.tree, node, before.chart.labels))
        });
        let ids = if is_secondary {
            &ids.second
        } else {
            &ids.first
        };
        output += &plot(pen, chart, kind, name, &inner, ids, same);
    }
    output
}

fn plot(
    pen: &Pen,
    chart: &Chart,
    kind: ChartKind,
    name: &str,
    series: &str,
    ids: &[String],
    same: Option<(&XmlTree, NodeId, Labels)>,
) -> String {
    let old =
        |names: &[&str]| same.map_or(String::new(), |(tree, node, _)| kept(tree, node, names));
    let or = |name: &str, default: String| {
        Some(old(&[name]))
            .filter(|s| !s.is_empty())
            .unwrap_or(default)
    };
    let mut out = String::new();
    match kind {
        ChartKind::Column => out += &pen.value("barDir", "col"),
        ChartKind::Bar => out += &pen.value("barDir", "bar"),
        ChartKind::Scatter => out += &pen.value("scatterStyle", "lineMarker"),
        ChartKind::Radar => out += &or("radarStyle", pen.value("radarStyle", "marker")),
        _ => {}
    }
    if kind.stacks() {
        let grouping = match (chart.grouping, kind) {
            (Grouping::Stacked, _) => "stacked",
            (Grouping::Percent, _) => "percentStacked",
            (Grouping::Clustered, ChartKind::Column | ChartKind::Bar) => "clustered",
            (Grouping::Clustered, _) => "standard",
        };
        out += &pen.value("grouping", grouping);
    }
    if kind != ChartKind::Stock {
        out += &pen.flag("varyColors", chart.varies || kind == ChartKind::Pie);
    }
    out += series;
    out += &match same {
        Some((tree, node, labels)) if labels == chart.labels => kept(tree, node, &["dLbls"]),
        _ => dots(pen, chart.labels, kind),
    };
    match kind {
        ChartKind::Column | ChartKind::Bar => {
            out += &pen.value("gapWidth", (chart.gap * 100.0).round().clamp(0.0, 500.0));
            let overlap = (chart.overlap * 100.0).round().clamp(-100.0, 100.0);
            if overlap != 0.0 {
                out += &pen.value("overlap", overlap);
            }
            out += &old(&["serLines"]);
        }
        ChartKind::Line => {
            out += &old(&["dropLines", "hiLowLines", "upDownBars"]);
            out += &pen.flag("marker", true);
        }
        ChartKind::Area => out += &old(&["dropLines"]),
        ChartKind::Pie => {
            out += &or("firstSliceAng", pen.value("firstSliceAng", 0));
            if chart.hole > 0.0 {
                out += &pen.value("holeSize", (chart.hole * 100.0).round().clamp(1.0, 90.0));
            }
        }
        ChartKind::Bubble => {
            out += &or("bubbleScale", pen.value("bubbleScale", 100));
            out += &old(&["showNegBubbles", "sizeRepresents"]);
        }
        ChartKind::Stock => {
            out += &old(&["dropLines"]);
            out += &or("hiLowLines", format!("<{}hiLowLines/>", pen.c));
            out += &old(&["upDownBars"]);
        }
        ChartKind::Scatter | ChartKind::Radar => {}
    }
    for id in ids {
        out += &pen.value("axId", id);
    }
    out += &old(&["extLst"]);
    pen.wrap(name, &out)
}
