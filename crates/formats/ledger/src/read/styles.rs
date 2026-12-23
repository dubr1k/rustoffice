//! Оформление из `styles.xml` и строки с разным оформлением частей.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::Theme;
use ro_opc::ns;
use ro_xlsx::{BORDER_LINES, BUILTIN_FORMATS};

use crate::{Align, Edge, Edges, Font, Look, Run, Script, Underline, VerticalAlign};

fn list(tree: &XmlTree, name: &str) -> Vec<NodeId> {
    let node = tree.child(tree.root(), ns::SHEET, name);
    node.map(|node| tree.elements(node).collect())
        .unwrap_or_default()
}

pub(super) fn number<T: std::str::FromStr>(tree: &XmlTree, node: NodeId, name: &str) -> Option<T> {
    tree.attribute(node, name)?.trim().parse().ok()
}

pub(super) fn is_on(tree: &XmlTree, node: NodeId, name: &str) -> bool {
    matches!(tree.attribute(node, name).as_deref(), Some("1" | "true"))
}

pub(super) fn looks(tree: &XmlTree, theme: &Theme) -> Vec<Look> {
    let mut codes: HashMap<u32, String> = BUILTIN_FORMATS
        .iter()
        .map(|(id, code)| (*id, (*code).to_owned()))
        .collect();
    for node in list(tree, "numFmts") {
        let id = number(tree, node, "numFmtId");
        if let Some((id, code)) = id.zip(tree.attribute(node, "formatCode")) {
            codes.insert(id, code.into_owned());
        }
    }
    let fonts: Vec<Font> = list(tree, "fonts")
        .into_iter()
        .map(|node| font(tree, node, theme))
        .collect();
    let fills = list(tree, "fills");
    let borders = list(tree, "borders");
    let one = |node: NodeId| {
        let place = |name: &str| number::<usize>(tree, node, name);
        let mut look = Look::default();
        if let Some(code) = place("numFmtId").and_then(|id| codes.get(&(id as u32))) {
            look.number.clone_from(code);
        }
        if let Some(font) = place("fontId").and_then(|at| fonts.get(at)) {
            look.font.clone_from(font);
        }
        let fill = place("fillId").and_then(|at| fills.get(at));
        look.fill = fill.and_then(|node| self::fill(tree, *node, theme));
        if let Some(node) = place("borderId").and_then(|at| borders.get(at)) {
            look.edges = edges(tree, *node, theme);
        }
        if let Some(node) = tree.child(node, ns::SHEET, "alignment") {
            alignment(tree, node, &mut look);
        }
        if let Some(node) = tree.child(node, ns::SHEET, "protection") {
            let locked = tree.attribute(node, "locked");
            look.is_locked = !matches!(locked.as_deref(), Some("0" | "false"));
            look.hides_formula = is_on(tree, node, "hidden");
        }
        look
    };
    let mut looks: Vec<Look> = list(tree, "cellXfs").into_iter().map(one).collect();
    if looks.is_empty() {
        looks.push(Look::default());
    }
    looks
}

fn font(tree: &XmlTree, node: NodeId, theme: &Theme) -> Font {
    let mut font = Font::default();
    for child in tree.elements(node) {
        let value = tree.attribute(child, "val");
        let is_on = !matches!(value.as_deref(), Some("0" | "false"));
        match tree.local_name(child) {
            "b" => font.bold = is_on,
            "i" => font.italic = is_on,
            "strike" => font.strike = is_on,
            "u" => {
                font.underline = match value.as_deref() {
                    Some("none") => Underline::None,
                    Some("double" | "doubleAccounting") => Underline::Double,
                    _ => Underline::Single,
                }
            }
            "vertAlign" => {
                font.script = match value.as_deref() {
                    Some("superscript") => Script::Above,
                    Some("subscript") => Script::Below,
                    _ => Script::Normal,
                }
            }
            "sz" => font.size = number(tree, child, "val").unwrap_or(font.size),
            "color" => font.color = theme.color(tree, child),
            "name" | "rFont" => {
                if let Some(name) = value {
                    font.name = name.into_owned();
                }
            }
            _ => {}
        }
    }
    font
}

/// Сплошная заливка или смесь цветов узора.
fn fill(tree: &XmlTree, node: NodeId, theme: &Theme) -> Option<[u8; 3]> {
    if let Some(gradient) = tree.child(node, ns::SHEET, "gradientFill") {
        let stop = tree.elements(gradient).next()?;
        return theme.color(tree, tree.elements(stop).next()?);
    }
    let pattern = tree.child(node, ns::SHEET, "patternFill")?;
    let color = |name: &str| theme.color(tree, tree.child(pattern, ns::SHEET, name)?);
    // Доля цвета узора поверх фона.
    let share = match tree.attribute(pattern, "patternType").as_deref()? {
        "none" => return None,
        "solid" => return color("fgColor"),
        "gray0625" => 0.0625,
        "gray125" => 0.125,
        "darkGray" => 0.75,
        "mediumGray" => 0.5,
        name if name.starts_with("light") => 0.25,
        _ => 0.5,
    };
    if share == 0.125 && tree.elements(pattern).next().is_none() {
        // Служебная заливка с номером 1.
        return None;
    }
    let front = color("fgColor").unwrap_or_default();
    let back = color("bgColor").unwrap_or([0xFF; 3]);
    let mix = |at: usize| {
        let mixed = f64::from(front[at]) * share + f64::from(back[at]) * (1.0 - share);
        mixed.round() as u8
    };
    Some([mix(0), mix(1), mix(2)])
}

fn edges(tree: &XmlTree, node: NodeId, theme: &Theme) -> Edges {
    let side = |name: &str| {
        let side = tree.child(node, ns::SHEET, name)?;
        let style = tree.attribute(side, "style")?;
        let mut lines = BORDER_LINES.iter();
        let (_, line) = lines.find(|(known, _)| *known == style)?;
        let color = tree.child(side, ns::SHEET, "color");
        Some(Edge {
            line: *line,
            color: color.and_then(|color| theme.color(tree, color)),
        })
    };
    Edges {
        sides: [side("left"), side("right"), side("top"), side("bottom")],
        diagonal: side("diagonal"),
        rises: is_on(tree, node, "diagonalUp"),
        falls: is_on(tree, node, "diagonalDown"),
    }
}

fn alignment(tree: &XmlTree, node: NodeId, look: &mut Look) {
    look.horizontal = match tree.attribute(node, "horizontal").as_deref() {
        Some("left") => Align::Left,
        Some("center") => Align::Center,
        Some("right") => Align::Right,
        Some("fill") => Align::Fill,
        Some("justify") => Align::Justify,
        Some("centerContinuous") => Align::Across,
        Some("distributed") => Align::Distributed,
        _ => Align::General,
    };
    look.vertical = match tree.attribute(node, "vertical").as_deref() {
        Some("top") => VerticalAlign::Top,
        Some("center") => VerticalAlign::Center,
        Some("justify") => VerticalAlign::Justify,
        Some("distributed") => VerticalAlign::Distributed,
        _ => VerticalAlign::Bottom,
    };
    look.rotation = match number::<i16>(tree, node, "textRotation").unwrap_or(0) {
        255 => Look::STACKED,
        turn if (91..=180).contains(&turn) => 90 - turn,
        turn => turn.clamp(0, 90),
    };
    look.wrap = is_on(tree, node, "wrapText");
    look.shrinks = is_on(tree, node, "shrinkToFit");
    look.indent = number(tree, node, "indent").unwrap_or(0);
}

/// Строки, части которых оформлены по-разному, по номеру.
pub(super) fn rich_strings(tree: &XmlTree, theme: &Theme) -> HashMap<usize, Vec<Run>> {
    let items = tree.children_named(tree.root(), ns::SHEET, "si");
    let known = items.enumerate().filter_map(|(index, item)| {
        let runs = runs(tree, item, theme);
        (!runs.is_empty()).then_some((index, runs))
    });
    known.collect()
}

/// Куски одной строки. Пусто — строка простая.
pub(super) fn runs(tree: &XmlTree, item: NodeId, theme: &Theme) -> Vec<Run> {
    let runs = tree.children_named(item, ns::SHEET, "r").map(|run| {
        let look = tree.child(run, ns::SHEET, "rPr");
        let text = tree.child(run, ns::SHEET, "t");
        let text = text.map_or_else(String::new, |node| tree.text(node));
        Run {
            text: ro_xlsx::text::decode(&text).into_owned(),
            font: look.map(|node| font(tree, node, theme)),
        }
    });
    runs.collect()
}
