//! Запись одного ряда. Линии тренда, планки погрешностей и всё, чего модель
//! не описывает, остаются прежними.

use std::fmt::Write as _;

use ro_charts::{Chart, ChartKind, Labels, Series};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::parts::{Pen, kept};

/// Ряд в прежней записи.
#[derive(Clone, Copy)]
pub(super) struct Known<'a> {
    pub tree: &'a XmlTree,
    pub node: NodeId,
    pub series: &'a Series,
    pub kind: ChartKind,
}

/// Ширина новой линии: два с четвертью пункта.
const WIDTH: u32 = 28_575;

/// Номер ряда и его место среди остальных.
pub(super) struct Order {
    pub index: usize,
    pub order: usize,
}

pub(super) fn xml(
    pen: &Pen,
    chart: &Chart,
    series: &Series,
    kind: ChartKind,
    place: &Order,
    known: Option<Known>,
) -> String {
    let same = known.filter(|known| known.kind == kind);
    // Прежняя запись элемента, если он не изменился.
    let raw = |names: &[&str], is_same: &dyn Fn(&Series) -> bool| {
        let known = same.filter(|known| is_same(known.series))?;
        Some(kept(known.tree, known.node, names))
    };
    let data = |names: &[&str], is_same: &dyn Fn(&Series) -> bool| {
        let known = known.filter(|known| is_same(known.series))?;
        Some(kept(known.tree, known.node, names)).filter(|text| !text.is_empty())
    };
    let other = |names: &[&str]| raw(names, &|_| true).unwrap_or_default();
    let is_traced = kind.is_traced();
    let is_drawn = |old: &Series| old.color == series.color && old.trace == series.trace;

    let mut out = pen.value("idx", place.index) + &pen.value("order", place.order);
    out += &data(&["tx"], &|old| old.name == series.name)
        .or_else(|| pen.name(&series.name))
        .unwrap_or_default();
    out += &raw(&["spPr"], &is_drawn).unwrap_or_else(|| look(pen, series, kind, same));
    if is_traced {
        out += &raw(&["marker"], &is_drawn).unwrap_or_else(|| marker(pen, series));
    }
    if kind == ChartKind::Stock {
        // Цену закрытия показывает чёрточка, остальные — концы отрезка.
        let is_close = place.order + 1 == chart.series.len();
        let symbol = pen.value("symbol", if is_close { "dash" } else { "none" });
        out += &raw(&["marker"], &is_drawn).unwrap_or_else(|| pen.wrap("marker", &symbol));
    }
    out += &other(&["invertIfNegative", "pictureOptions", "explosion"]);
    out += &raw(&["dPt"], &|old| old.colors == series.colors)
        .unwrap_or_else(|| points(pen, series, kind));
    out += &raw(&["dLbls"], &|old| old.labels == series.labels).unwrap_or_else(|| {
        let labels = series.labels;
        labels.map_or(String::new(), |labels| dots(pen, labels, kind))
    });
    out += &other(&["trendline", "errBars"]);
    let numbers = |name: &str, data: &ro_charts::DataRange<Option<f64>>| {
        pen.numbers(name, data, chart.is_percent)
            .unwrap_or_default()
    };
    if kind.is_numeric() {
        out += &data(&["xVal"], &|old| old.positions == series.positions)
            .unwrap_or_else(|| numbers("xVal", &series.positions));
        out += &same
            .and_then(|_| data(&["yVal"], &|old| old.values == series.values))
            .unwrap_or_else(|| numbers("yVal", &series.values));
        if kind == ChartKind::Bubble {
            out += &data(&["bubbleSize"], &|old| old.sizes == series.sizes)
                .unwrap_or_else(|| numbers("bubbleSize", &series.sizes));
            out += &same.map_or_else(|| pen.flag("bubble3D", false), |_| other(&["bubble3D"]));
        }
    } else {
        out += &data(&["cat"], &|old| old.categories == series.categories)
            .or_else(|| pen.texts("cat", &series.categories))
            .unwrap_or_default();
        out += &data(&["val"], &|old| old.values == series.values)
            .unwrap_or_else(|| numbers("val", &series.values));
        out += &other(&["shape"]);
    }
    if matches!(kind, ChartKind::Line | ChartKind::Scatter) {
        out += &pen.flag("smooth", series.trace.smooth);
    }
    out += &other(&["extLst"]);
    pen.wrap("ser", &out)
}

fn is_line(kind: ChartKind) -> bool {
    matches!(
        kind,
        ChartKind::Line | ChartKind::Scatter | ChartKind::Radar | ChartKind::Stock
    )
}

fn look(pen: &Pen, series: &Series, kind: ChartKind, known: Option<Known>) -> String {
    let Some(color) = series.color else {
        // Линия скрыта явно: сам Office её проводит.
        let is_hidden = is_line(kind) && (!series.trace.line || kind == ChartKind::Stock);
        return match is_hidden {
            true => pen.look("<a:ln><a:noFill/></a:ln>"),
            false => String::new(),
        };
    };
    let fill = pen.fill(color);
    if !is_line(kind) {
        return pen.look(&fill);
    }
    if !series.trace.line || kind == ChartKind::Stock {
        // Цвет остаётся в заливке, чтобы линию можно было вернуть.
        return pen.look(&format!("{fill}<a:ln><a:noFill/></a:ln>"));
    }
    let width = known.and_then(|known| {
        let tree = known.tree;
        let look = tree.child(known.node, ns::CHART, "spPr")?;
        let line = tree.child(look, ns::DRAWING, "ln")?;
        tree.attribute(line, "w")?.parse::<u32>().ok()
    });
    let width = width.unwrap_or(WIDTH);
    pen.look(&format!(
        "<a:ln w=\"{width}\" cap=\"rnd\">{fill}<a:round/></a:ln>"
    ))
}

fn marker(pen: &Pen, series: &Series) -> String {
    if !series.trace.marker {
        return pen.wrap("marker", &pen.value("symbol", "none"));
    }
    let look = series.color.map_or(String::new(), |color| {
        let fill = pen.fill(color);
        pen.look(&format!("{fill}<a:ln w=\"9525\">{fill}</a:ln>"))
    });
    let shape = pen.value("symbol", "circle") + &pen.value("size", 5);
    pen.wrap("marker", &(shape + &look))
}

fn points(pen: &Pen, series: &Series, kind: ChartKind) -> String {
    let mut out = String::new();
    for (index, color) in &series.colors {
        let fill = pen.fill(*color);
        // Белая граница отделяет соседние сектора.
        let edge = match kind {
            ChartKind::Pie => {
                "<a:ln w=\"19050\"><a:solidFill><a:srgbClr val=\"FFFFFF\"/></a:solidFill></a:ln>"
            }
            _ => "",
        };
        let look = pen.look(&(fill + edge));
        let flat = match kind {
            ChartKind::Column | ChartKind::Bar => pen.flag("invertIfNegative", false),
            _ => String::new(),
        };
        let inner = pen.value("idx", index) + &flat + &pen.flag("bubble3D", false) + &look;
        let _ = write!(out, "{}", pen.wrap("dPt", &inner));
    }
    out
}

/// Подписи точек.
pub(super) fn dots(pen: &Pen, labels: Labels, kind: ChartKind) -> String {
    let share = labels.percent && kind == ChartKind::Pie;
    let mut out = String::new();
    out += &pen.flag("showLegendKey", false);
    out += &pen.flag("showVal", labels.value);
    out += &pen.flag("showCatName", labels.category);
    out += &pen.flag("showSerName", false);
    out += &pen.flag("showPercent", share);
    out += &pen.flag("showBubbleSize", false);
    pen.wrap("dLbls", &out)
}
