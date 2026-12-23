//! Запись осей.

use ro_charts::{AxisLook, Chart, ChartKind};
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;

use super::parts::Pen;
use super::read::value;

/// Номера осей: категорий и значений. У круга осей нет.
#[derive(Debug, Clone, Default, PartialEq)]
pub(super) struct Ids {
    pub first: Vec<String>,
    pub second: Vec<String>,
}

impl Ids {
    pub fn new(chart: &Chart) -> Self {
        let pair = |start: u32| vec![start.to_string(), (start + 1).to_string()];
        let has_second = chart.series.iter().any(|own| own.is_secondary);
        Self {
            first: match chart.kind {
                ChartKind::Pie => Vec::new(),
                _ => pair(500_000_001),
            },
            second: match has_second {
                true => pair(500_000_003),
                false => Vec::new(),
            },
        }
    }
}

/// Диаграммы с одинаковым устройством осей пользуются одной записью.
pub(super) fn frame(chart: &Chart) -> (u8, bool) {
    let kind = match chart.kind {
        ChartKind::Pie => 0,
        ChartKind::Bar => 1,
        ChartKind::Scatter | ChartKind::Bubble => 2,
        ChartKind::Radar => 3,
        _ => 4,
    };
    (kind, chart.series.iter().any(|own| own.is_secondary))
}

struct Axis<'a> {
    element: &'a str,
    side: &'a str,
    look: &'a AxisLook,
    ids: [&'a str; 2],
    is_hidden: bool,
    /// Линия оси проходит у дальнего края.
    is_far: bool,
}

/// Новые оси целиком.
pub(super) fn all(pen: &Pen, chart: &Chart, ids: &Ids) -> String {
    let [across, up] = ids.first.as_slice() else {
        return String::new();
    };
    let (below, beside) = match chart.kind {
        ChartKind::Bar => ("l", "b"),
        _ => ("b", "l"),
    };
    let element = match chart.kind.is_numeric() {
        true => "valAx",
        false => "catAx",
    };
    let mut output = axis(
        pen,
        chart,
        &Axis {
            element,
            side: below,
            look: &chart.across,
            ids: [across, up],
            is_hidden: chart.across.is_hidden,
            is_far: false,
        },
    );
    output += &axis(
        pen,
        chart,
        &Axis {
            element: "valAx",
            side: beside,
            look: &chart.up,
            ids: [up, across],
            is_hidden: chart.up.is_hidden,
            is_far: false,
        },
    );
    if let [across, up] = ids.second.as_slice() {
        // Вторая ось категорий нужна файлу, но на диаграмме её не видно.
        let plain = AxisLook::default();
        output += &axis(
            pen,
            chart,
            &Axis {
                element: "valAx",
                side: "r",
                look: &chart.second,
                ids: [up, across],
                is_hidden: chart.second.is_hidden,
                is_far: true,
            },
        );
        output += &axis(
            pen,
            chart,
            &Axis {
                element: "catAx",
                side: "b",
                look: &plain,
                ids: [across, up],
                is_hidden: true,
                is_far: false,
            },
        );
    }
    output
}

fn scaling(pen: &Pen, look: &AxisLook, orientation: &str) -> String {
    let mut inner = pen.value("orientation", orientation);
    if let Some(high) = look.high {
        inner += &pen.value("max", high);
    }
    if let Some(low) = look.low {
        inner += &pen.value("min", low);
    }
    pen.wrap("scaling", &inner)
}

fn grid(pen: &Pen) -> String {
    let line = "<a:ln w=\"9525\"><a:solidFill><a:srgbClr val=\"D9D9D9\"/></a:solidFill></a:ln>";
    pen.wrap("majorGridlines", &pen.look(line))
}

fn axis(pen: &Pen, chart: &Chart, axis: &Axis) -> String {
    let look = axis.look;
    let mut out = pen.value("axId", axis.ids[0]);
    out += &scaling(pen, look, "minMax");
    out += &pen.flag("delete", axis.is_hidden);
    out += &pen.value("axPos", axis.side);
    if look.grid {
        out += &grid(pen);
    }
    if let Some(title) = &look.title {
        out += &pen.title(title, None, matches!(axis.side, "l" | "r"));
    }
    let is_value = axis.element == "valAx";
    let is_share = chart.is_percent || chart.grouping == ro_charts::Grouping::Percent;
    let format = match is_value && is_share && !chart.kind.is_numeric() {
        true => "0%",
        false => "General",
    };
    out += &format!(
        "<{}numFmt formatCode=\"{format}\" sourceLinked=\"0\"/>",
        pen.c
    );
    out += &pen.value("majorTickMark", "none");
    out += &pen.value("minorTickMark", "none");
    out += &pen.value("tickLblPos", if is_value { "nextTo" } else { "low" });
    out += &pen.value("crossAx", axis.ids[1]);
    out += &pen.value("crosses", if axis.is_far { "max" } else { "autoZero" });
    if is_value {
        let between = match chart.kind.is_numeric() {
            true => "midCat",
            false => "between",
        };
        out += &pen.value("crossBetween", between);
    } else {
        out += &pen.flag("auto", true);
        out += &pen.value("lblAlgn", "ctr");
        out += &pen.value("lblOffset", 100);
        out += &pen.flag("noMultiLvlLbl", false);
    }
    pen.wrap(axis.element, &out)
}

/// Элементы оси в том порядке, которого требует схема.
const ORDER: [&str; 8] = [
    "axId",
    "scaling",
    "delete",
    "axPos",
    "majorGridlines",
    "minorGridlines",
    "title",
    "numFmt",
];

/// Правит прежнюю ось: название, границы и сетку. Остальное остаётся.
pub(super) fn change(
    pen: &Pen,
    tree: &XmlTree,
    node: NodeId,
    old: &AxisLook,
    new: &AxisLook,
    patch: &mut Patch,
) {
    let after = |name: &str| {
        let place = ORDER.iter().position(|known| *known == name).unwrap_or(0);
        let before = &ORDER[..place];
        let known = tree.elements(node);
        let known = known.filter(|child| before.contains(&tree.local_name(*child)));
        known.map(|child| tree.span(child).end).max()
    };
    let mut set = |name: &str, text: Option<String>| match (tree.child(node, ns::CHART, name), text)
    {
        (Some(known), Some(text)) => patch.replace(tree.span(known), text),
        (Some(known), None) => patch.delete(tree.span(known)),
        (None, Some(text)) => {
            if let Some(at) = after(name) {
                patch.insert(at, text);
            }
        }
        (None, None) => {}
    };
    if (old.low, old.high) != (new.low, new.high) {
        let known = tree.child(node, ns::CHART, "scaling");
        let turned = known.and_then(|node| value(tree, node, "orientation"));
        let base = known.map_or(String::new(), |node| {
            super::parts::kept(tree, node, &["logBase"])
        });
        let text = scaling(pen, new, turned.as_deref().unwrap_or("minMax"));
        let open = format!("<{}scaling>", pen.c);
        set(
            "scaling",
            Some(text.replacen(&open, &format!("{open}{base}"), 1)),
        );
    }
    if old.grid != new.grid {
        set("majorGridlines", new.grid.then(|| grid(pen)));
    }
    if old.title != new.title {
        let side = value(tree, node, "axPos").unwrap_or_default();
        let is_upright = matches!(side.as_str(), "l" | "r");
        let title = new.title.as_ref();
        set("title", title.map(|text| pen.title(text, None, is_upright)));
    }
}
