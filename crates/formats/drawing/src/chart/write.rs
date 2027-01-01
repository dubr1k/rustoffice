//! Новая диаграмма и правка существующей.

use ro_charts::{Chart, Scheme, Side};
use ro_codecs::xml::{NodeId, XmlTree};
use ro_codecs::{Limits, Patch};
use ro_i18n::Phrase;
use ro_opc::ns;

use super::axes::{self, Ids};
use super::parts::Pen;
use super::plots::{self, Before};
use super::read::{is_editable, plot_area, plots as known_plots, read, source, value};
use crate::Palette;

pub(super) const BROKEN: Phrase = Phrase::new(
    "запись диаграммы не читается",
    "the chart record cannot be read",
);
const PARTIAL: Phrase = Phrase::new(
    "в диаграмме есть части, которые программа не показывает, поэтому меняются только название и легенда",
    "the chart has parts the program does not show, so only its title and legend can be changed",
);

fn style(scheme: Scheme) -> u32 {
    match scheme {
        Scheme::Gray => 1,
        Scheme::Colorful => 2,
        Scheme::Shades(accent) => 3 + u32::from(accent.min(5)),
    }
}

fn legend(pen: &Pen, side: Side) -> String {
    let side = match side {
        Side::Right => "r",
        Side::Left => "l",
        Side::Top => "t",
        Side::Bottom => "b",
    };
    let inner = pen.value("legendPos", side) + &pen.flag("overlay", false);
    pen.wrap("legend", &inner)
}

/// Запись новой диаграммы. `size` — кегль надписей в сотых долях пункта,
/// `book` — отношение ко встроенной книге с данными.
pub fn create(chart: &Chart, size: Option<u32>, book: Option<&str>) -> String {
    let pen = Pen {
        c: "c:",
        accents: &chart.accents,
    };
    let ids = Ids::new(chart);
    let mut inner = String::new();
    if let Some(title) = &chart.title {
        let size = size.map(|size| size * 7 / 5);
        inner += &pen.title(title, size.or(Some(1400)), false);
    }
    inner += &pen.flag("autoTitleDeleted", chart.title.is_none());
    let mut area = format!(
        "<c:layout/>{}{}",
        plots::all(&pen, chart, &ids, None),
        axes::all(&pen, chart, &ids)
    );
    if let Some(color) = chart.field {
        area += &pen.look(&pen.fill(color));
    }
    inner += &pen.wrap("plotArea", &area);
    if let Some(side) = chart.legend {
        inner += &legend(&pen, side);
    }
    inner += &pen.flag("plotVisOnly", true);
    inner += &pen.value("dispBlanksAs", "gap");
    let mut out = pen.flag("date1904", false) + &pen.flag("roundedCorners", false);
    out += &pen.value("style", style(chart.scheme));
    out += &pen.wrap("chart", &inner);
    if let Some(color) = chart.background {
        out += &pen.look(&pen.fill(color));
    }
    if let Some(size) = size {
        out += &pen.text(size);
    }
    if let Some(book) = book {
        out +=
            &format!("<c:externalData r:id=\"{book}\"><c:autoUpdate val=\"0\"/></c:externalData>");
    }
    format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\" standalone=\"yes\"?>\n<c:chartSpace xmlns:c=\"{}\" xmlns:a=\"{}\" xmlns:r=\"{}\">{out}</c:chartSpace>",
        ns::CHART,
        ns::DRAWING,
        ns::REL
    )
}

/// Ссылка на вложенную книгу с данными в записи, где её не было.
pub fn link_book(bytes: &[u8], book: &str, limits: &Limits) -> Result<Vec<u8>, Phrase> {
    let tree = XmlTree::parse("chart", bytes, limits).map_err(|_| BROKEN)?;
    let root = tree.root();
    let c = tree.prefix(root);
    let xml = format!(
        "<{c}externalData xmlns:r=\"{}\" r:id=\"{book}\"><{c}autoUpdate val=\"0\"/></{c}externalData>",
        ns::REL
    );
    // Схема требует ссылку перед параметрами печати.
    let later = ["printSettings", "userShapes", "extLst"];
    let next = tree
        .elements(root)
        .find(|node| later.contains(&tree.local_name(*node)));
    let end = tree.inner(root).map(|inner| inner.end);
    let at = next.map(|node| tree.span(node).start).or(end);
    let mut patch = Patch::new();
    patch.insert(at.ok_or(BROKEN)?, xml);
    let output = patch.apply(tree.source()).map_err(|_| BROKEN)?;
    Ok(output.into_bytes())
}

/// Приводит запись к виду `wanted`. Чего модель не описывает, остаётся.
pub fn update(
    bytes: &[u8],
    palette: &Palette,
    wanted: &Chart,
    limits: &Limits,
) -> Result<Vec<u8>, Phrase> {
    let tree = XmlTree::parse("chart", bytes, limits).map_err(|_| BROKEN)?;
    let old = read(&tree, palette).ok_or(BROKEN)?;
    let root = tree.root();
    let chart = tree.child(root, ns::CHART, "chart").ok_or(BROKEN)?;
    let area = plot_area(&tree).ok_or(BROKEN)?;
    let c = tree.prefix(root).to_owned();
    let pen = Pen {
        c: &c,
        accents: &old.accents,
    };
    let mut patch = Patch::new();
    if old.title != wanted.title {
        retitle(&pen, &tree, chart, wanted.title.as_deref(), &mut patch);
    }
    if old.legend != wanted.legend {
        relegend(&pen, &tree, chart, area, wanted.legend, &mut patch);
    }
    if old.scheme != wanted.scheme {
        restyle(&pen, &tree, chart, wanted.scheme, &mut patch);
    }
    let plain = |chart: &Chart| Chart {
        title: None,
        legend: None,
        scheme: Scheme::default(),
        accents: Vec::new(),
        ..chart.clone()
    };
    if plain(&old) != plain(wanted) {
        if !is_editable(&tree) {
            return Err(PARTIAL);
        }
        replot(&pen, &tree, chart, area, &old, wanted, &mut patch)?;
    }
    let output = patch.apply(tree.source()).map_err(|_| BROKEN)?;
    // Запись проверяется сразу: неверная правка до файла не доходит.
    let tree = XmlTree::parse("chart", output.as_bytes(), limits).map_err(|_| BROKEN)?;
    let new = read(&tree, palette).ok_or(BROKEN)?;
    match new.series.len() == wanted.series.len() && new.kind == wanted.kind {
        true => Ok(output.into_bytes()),
        false => Err(BROKEN),
    }
}

fn retitle(pen: &Pen, tree: &XmlTree, chart: NodeId, text: Option<&str>, patch: &mut Patch) {
    let known = tree.child(chart, ns::CHART, "title");
    match (known, text) {
        (Some(known), Some(text)) => {
            // Одна строка меняется внутри прежнего оформления.
            let mut runs = tree.descendants_named(known, ns::DRAWING, "t");
            match (runs.next(), runs.next(), text.contains('\n')) {
                (Some(run), None, false) => {
                    let a = tree.prefix(run);
                    let text = ro_codecs::xml::escape_text(text);
                    patch.replace(tree.span(run), format!("<{a}t>{text}</{a}t>"));
                }
                _ => patch.replace(tree.span(known), pen.title(text, Some(1400), false)),
            }
        }
        (Some(known), None) => patch.delete(tree.span(known)),
        (None, Some(text)) => {
            if let Some(inner) = tree.inner(chart) {
                patch.insert(inner.start, pen.title(text, Some(1400), false));
            }
        }
        (None, None) => {}
    }
    // Без этой отметки Office сам ставит названием имя единственного ряда.
    let mark = pen.flag("autoTitleDeleted", text.is_none());
    match tree.child(chart, ns::CHART, "autoTitleDeleted") {
        Some(node) => patch.replace(tree.span(node), mark),
        None => {
            let inner = tree.inner(chart).map(|inner| inner.start);
            let at = known.map(|node| tree.span(node).end).or(inner);
            if let Some(at) = at {
                patch.insert(at, mark);
            }
        }
    }
}

fn relegend(
    pen: &Pen,
    tree: &XmlTree,
    chart: NodeId,
    area: NodeId,
    side: Option<Side>,
    patch: &mut Patch,
) {
    match (tree.child(chart, ns::CHART, "legend"), side) {
        (Some(known), Some(side)) => patch.replace(tree.span(known), legend(pen, side)),
        (Some(known), None) => patch.delete(tree.span(known)),
        (None, Some(side)) => patch.insert(tree.span(area).end, legend(pen, side)),
        (None, None) => {}
    }
}

fn restyle(pen: &Pen, tree: &XmlTree, chart: NodeId, scheme: Scheme, patch: &mut Patch) {
    let root = tree.root();
    let number = pen.value("style", style(scheme));
    let is_style = |node: &NodeId| {
        let is_choice = tree.local_name(*node) == "AlternateContent";
        let mut inner = tree.descendants(*node);
        tree.is(*node, ns::CHART, "style")
            || is_choice && inner.any(|node| tree.local_name(node) == "style")
    };
    let mut known = tree.elements(root).filter(is_style);
    match known.next() {
        Some(first) => {
            patch.replace(tree.span(first), number);
            known.for_each(|node| patch.delete(tree.span(node)));
        }
        None => {
            // Стиль стоит после общих отметок и до защиты и самой диаграммы.
            let before = ["date1904", "lang", "roundedCorners"];
            let above = tree.elements(root);
            let above = above.filter(|node| before.contains(&tree.local_name(*node)));
            let end = above.map(|node| tree.span(node).end).max();
            patch.insert(end.unwrap_or(tree.span(chart).start), number);
        }
    }
}

/// Записывает графики заново. Неизменившиеся части рядов и осей переносятся
/// из прежней записи.
fn replot(
    pen: &Pen,
    tree: &XmlTree,
    chart: NodeId,
    area: NodeId,
    old: &Chart,
    new: &Chart,
    patch: &mut Patch,
) -> Result<(), Phrase> {
    let (plots, _) = known_plots(tree, area);
    let is_same_frame = axes::frame(old) == axes::frame(new);
    let first = plots.first().ok_or(BROKEN)?;
    let ids = match is_same_frame {
        true => {
            let second = plots
                .iter()
                .find(|plot| plot.axes.get(1) != first.axes.get(1));
            Ids {
                first: first.axes.clone(),
                second: second.map(|plot| plot.axes.clone()).unwrap_or_default(),
            }
        }
        false => Ids::new(new),
    };
    let before = Before {
        tree,
        area,
        chart: old,
    };
    patch.replace(
        tree.span(first.node),
        plots::all(pen, new, &ids, Some(&before)),
    );
    for plot in &plots[1..] {
        patch.delete(tree.span(plot.node));
    }
    let is_axis = |node: &NodeId| tree.local_name(*node).ends_with("Ax");
    let axes: Vec<NodeId> = tree.elements(area).filter(is_axis).collect();
    if is_same_frame {
        let axis = |ids: &[String], order: usize| {
            let id = ids.get(order)?;
            let mut axes = axes.iter().copied();
            axes.find(|node| value(tree, *node, "axId").as_ref() == Some(id))
        };
        for (node, old, new) in [
            (axis(&ids.first, 0), &old.across, &new.across),
            (axis(&ids.first, 1), &old.up, &new.up),
            (axis(&ids.second, 1), &old.second, &new.second),
        ] {
            if let Some(node) = node {
                axes::change(pen, tree, node, old, new, patch);
            }
        }
    } else {
        let end = plots.iter().map(|plot| tree.span(plot.node).end).max();
        patch.insert(
            end.unwrap_or(tree.span(area).end),
            axes::all(pen, new, &ids),
        );
        axes.iter().for_each(|node| patch.delete(tree.span(*node)));
    }
    // Объёмные стены и пол нужны только объёмной диаграмме.
    let is_deep = plots
        .iter()
        .any(|plot| tree.local_name(plot.node).contains("3D"));
    if is_deep {
        for name in ["view3D", "floor", "sideWall", "backWall"] {
            if let Some(node) = tree.child(chart, ns::CHART, name) {
                patch.delete(tree.span(node));
            }
        }
    }
    let is_known = |own: &ro_charts::Series| {
        own.origin
            .is_none_or(|origin| source(tree, area, origin).is_some())
    };
    match new.series.iter().all(is_known) {
        true => Ok(()),
        false => Err(BROKEN),
    }
}
