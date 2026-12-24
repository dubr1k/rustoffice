//! Отдельные части chartStyle и chartColorStyle задают оформление по умолчанию.
//! Явные цвета текста, рядов и точек остаются приоритетными.
use crate::Palette;
use ro_charts::{Chart, ChartSource, Scheme};
use ro_codecs::Limits;
use ro_codecs::xml::XmlTree;
use ro_opc::ns;

const STYLE: &str = "http://schemas.microsoft.com/office/drawing/2012/chartStyle";
const MAX_COLORS: usize = 256;

pub fn apply_appearance(
    chart: &mut Chart,
    source: &ChartSource,
    palette: &Palette,
    limits: &Limits,
) {
    if let Some(colors) = source.colors.as_ref()
        && let Ok(tree) = XmlTree::parse("chartColorStyle", &colors.content, limits)
        && let Some(colors) = cycle(&tree, palette)
    {
        chart.accents = colors;
        chart.scheme = Scheme::Colorful;
    }
    let Some(style) = source.style.as_ref() else {
        return;
    };
    let Ok(tree) = XmlTree::parse("chartStyle", &style.content, limits) else {
        return;
    };
    let root = tree.root();
    if !tree.is(root, STYLE, "chartStyle") {
        return;
    }
    let solid = |name: &str| {
        let entry = tree.child(root, STYLE, name)?;
        let properties = tree.child(entry, STYLE, "spPr")?;
        palette.solid(&tree, properties)
    };
    chart.background = chart.background.or_else(|| solid("chartArea"));
    chart.field = chart.field.or_else(|| solid("plotArea"));
    if chart.ink.is_none() {
        chart.ink = ["categoryAxis", "valueAxis", "chartArea"]
            .into_iter()
            .find_map(|name| {
                let entry = tree.child(root, STYLE, name)?;
                tree.child(entry, STYLE, "defRPr")
                    .and_then(|n| palette.solid(&tree, n))
                    .or_else(|| palette.inside(&tree, tree.child(entry, STYLE, "fontRef")?))
            });
    }
}

/// Не сдвигаем порядок цветов, если хотя бы один не удалось прочитать.
fn cycle(tree: &XmlTree, palette: &Palette) -> Option<Vec<[u8; 3]>> {
    let root = tree.root();
    if !tree.is(root, STYLE, "colorStyle")
        || tree.attribute(root, "meth").is_some_and(|v| v != "cycle")
    {
        return None;
    }
    let mut colors = Vec::new();
    let mut variations = Vec::new();
    for node in tree.elements(root) {
        if tree.is(node, STYLE, "variation") {
            if variations.len() == MAX_COLORS {
                return None;
            }
            variations.push(node);
        } else if tree.namespace(node) == ns::DRAWING {
            if colors.len() == MAX_COLORS {
                return None;
            }
            colors.push(palette.color(tree, node)?);
        }
    }
    if colors.is_empty() {
        return None;
    }
    if variations.is_empty() {
        return Some(colors);
    }
    let mut result = Vec::new();
    for variation in variations {
        for &color in &colors {
            if result.len() == MAX_COLORS {
                return Some(result);
            }
            result.push(Palette::adjust(tree, variation, color));
        }
    }
    Some(result)
}
