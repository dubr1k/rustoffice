//! Прямое оформление символов и абзацев.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_writer::{
    Alignment, BorderStyle, Fill, LineSpacing, ParagraphEdges, ParagraphFormat, TabKind, TabLeader,
    TabStop, TextFormat,
};

use super::styles::Theme;
use super::{attribute, child_value, is_on, toggle};

pub(crate) fn text_format(tree: &XmlTree, node: Option<NodeId>, theme: &Theme) -> TextFormat {
    let Some(node) = node else {
        return TextFormat::default();
    };
    TextFormat {
        bookmarks: Vec::new(),
        control: None,
        bold: toggle(tree, node, "b"),
        italic: toggle(tree, node, "i"),
        underline: child_value(tree, node, "u").map(|value| is_on(Some(&value))),
        strike: toggle(tree, node, "strike"),
        half_points: child_value(tree, node, "sz").and_then(|value| size(&value)),
        color: child_value(tree, node, "color").and_then(|value| color(&value)),
        fill: marker(tree, node).or_else(|| shading(tree, node)),
        font: font(tree, node, theme),
        style: child_value(tree, node, "rStyle"),
        revision: None,
        link: None,
        comments: Vec::new(),
    }
}

/// Цвет маркера. Запись `none` убирает маркер, но не заливку.
fn marker(tree: &XmlTree, node: NodeId) -> Option<Fill> {
    let name = child_value(tree, node, "highlight")?;
    let color = match name.as_str() {
        "yellow" => [255, 255, 0],
        "green" => [0, 255, 0],
        "cyan" => [0, 255, 255],
        "magenta" => [255, 0, 255],
        "blue" => [0, 0, 255],
        "red" => [255, 0, 0],
        "darkBlue" => [0, 0, 128],
        "darkCyan" => [0, 128, 128],
        "darkGreen" => [0, 128, 0],
        "darkMagenta" => [128, 0, 128],
        "darkRed" => [128, 0, 0],
        "darkYellow" => [128, 128, 0],
        "darkGray" => [128, 128, 128],
        "lightGray" => [192, 192, 192],
        "black" => [0, 0, 0],
        "white" => [255, 255, 255],
        _ => return None,
    };
    Some(Fill::Color(color))
}

/// Заливка `w:shd`. Узор показывается ровным цветом той же плотности.
pub(crate) fn shading(tree: &XmlTree, node: NodeId) -> Option<Fill> {
    let shade = tree.child(node, ns::WORD, "shd")?;
    let paint = |name| attribute(tree, shade, name).and_then(|value| color(&value));
    let kind = attribute(tree, shade, "val").unwrap_or_default();
    let share = match kind.as_str() {
        "solid" => 100,
        kind => kind
            .strip_prefix("pct")
            .and_then(|value| value.parse::<u32>().ok())
            .map_or(0, |value| value.min(100)),
    };
    let ground = paint("fill");
    if share == 0 {
        return Some(ground.map_or(Fill::None, Fill::Color));
    }
    let (ink, ground) = (
        paint("color").unwrap_or_default(),
        ground.unwrap_or([255; 3]),
    );
    let mix = |index: usize| {
        let sum = u32::from(ink[index]) * share + u32::from(ground[index]) * (100 - share);
        (sum / 100) as u8
    };
    Some(Fill::Color([mix(0), mix(1), mix(2)]))
}

fn edges(tree: &XmlTree, node: NodeId) -> Option<ParagraphEdges> {
    let group = tree.child(node, ns::WORD, "pBdr")?;
    let side = |names: [&str; 2]| {
        let mut names = names.iter();
        let line = names.find_map(|name| tree.child(group, ns::WORD, name))?;
        if matches!(attribute(tree, line, "val")?.as_str(), "none" | "nil") {
            return None;
        }
        let style = BorderStyle {
            protected: false,
            ..super::borders::style(tree, line)
        };
        let space = attribute(tree, line, "space").and_then(|value| value.parse::<u8>().ok());
        Some((style, space.unwrap_or(0).min(31)))
    };
    Some(ParagraphEdges([
        side(["top", "top"]),
        side(["left", "start"]),
        side(["bottom", "bottom"]),
        side(["right", "end"]),
    ]))
}

/// Половины пункта. Встречается и запись с единицей: `12pt`.
fn size(value: &str) -> Option<u16> {
    let number = match value.strip_suffix("pt") {
        Some(points) => points.parse::<f64>().ok()? * 2.0,
        None => value.parse::<f64>().ok()?,
    };
    (1.0..=3276.0)
        .contains(&number)
        .then(|| number.round() as u16)
}

pub(crate) fn color(value: &str) -> Option<[u8; 3]> {
    let digits = value.strip_prefix('#').unwrap_or(value);
    if digits.len() != 6 {
        return None;
    }
    let number = u32::from_str_radix(digits, 16).ok()?;
    let [_, red, green, blue] = number.to_be_bytes();
    Some([red, green, blue])
}

fn font(tree: &XmlTree, node: NodeId, theme: &Theme) -> Option<String> {
    let fonts = tree.child(node, ns::WORD, "rFonts")?;
    ["asciiTheme", "hAnsiTheme"]
        .iter()
        .find_map(|name| theme.font(&attribute(tree, fonts, name)?))
        .or_else(|| attribute(tree, fonts, "ascii"))
        .or_else(|| attribute(tree, fonts, "hAnsi"))
}

/// Целое число двадцатых долей пункта. Strict допускает единицы измерения.
fn twips(value: &str) -> Option<i32> {
    if let Ok(number) = value.parse::<f64>() {
        return Some(number.clamp(-1e6, 1e6) as i32);
    }
    let split = value.len().checked_sub(2)?;
    let number = value.get(..split)?.parse::<f64>().ok()?;
    let factor = match value.get(split..)? {
        "pt" => 20.0,
        "in" => 1440.0,
        "cm" => 1440.0 / 2.54,
        "mm" => 144.0 / 2.54,
        "pc" | "pi" => 240.0,
        _ => return None,
    };
    Some((number * factor).round().clamp(-1e6, 1e6) as i32)
}

pub(crate) fn length(tree: &XmlTree, node: NodeId, name: &str) -> Option<i32> {
    twips(&attribute(tree, node, name)?)
}

pub(crate) fn alignment(tree: &XmlTree, node: NodeId) -> Option<Alignment> {
    Some(match child_value(tree, node, "jc")?.as_str() {
        "center" => Alignment::Center,
        "right" | "end" => Alignment::End,
        "both" | "distribute" => Alignment::Justify,
        _ => Alignment::Start,
    })
}

/// Позиция из `w:tab`. `None` — запись, которую модель не выражает.
fn tab_stop(tree: &XmlTree, node: NodeId) -> Option<TabStop> {
    if !tree.is(node, ns::WORD, "tab") || tree.elements(node).next().is_some() {
        return None;
    }
    let at = length(tree, node, "pos").filter(|at| (1..=TabStop::MAX).contains(at))?;
    let kind = match attribute(tree, node, "val")?.as_str() {
        "left" | "start" => TabKind::Left,
        "center" => TabKind::Center,
        "right" | "end" => TabKind::Right,
        "decimal" => TabKind::Decimal,
        "bar" => TabKind::Bar,
        "clear" => TabKind::Clear,
        _ => return None,
    };
    let leader = attribute(tree, node, "leader");
    if tree.attributes(node).len() != 2 + usize::from(leader.is_some()) {
        return None;
    }
    let leader = match leader.as_deref() {
        None | Some("none") => TabLeader::None,
        Some("dot") => TabLeader::Dots,
        Some("hyphen") => TabLeader::Hyphens,
        Some("underscore") => TabLeader::Line,
        Some("heavy") => TabLeader::Heavy,
        Some("middleDot") => TabLeader::MiddleDots,
        Some(_) => return None,
    };
    Some(TabStop { at, kind, leader })
}

pub(crate) fn paragraph_format(tree: &XmlTree, node: Option<NodeId>) -> ParagraphFormat {
    let Some(node) = node else {
        return ParagraphFormat::default();
    };
    let mut tabs = Vec::new();
    let custom_tabs = tree.child(node, ns::WORD, "tabs").is_some_and(|group| {
        if !tree.attributes(group).is_empty()
            || tree.children_named(node, ns::WORD, "tabs").count() != 1
        {
            return true;
        }
        for t in tree.elements(group) {
            let Some(stop) = tab_stop(tree, t) else {
                return true;
            };
            let is_repeated = tabs.iter().any(|known: &TabStop| known.at == stop.at);
            if tabs.len() >= ParagraphFormat::MAX_TABS || is_repeated {
                return true;
            }
            tabs.push(stop);
        }
        tabs.sort_unstable_by_key(|stop| stop.at);
        tabs.is_empty()
    });
    if custom_tabs {
        tabs.clear();
    }
    let spacing = tree.child(node, ns::WORD, "spacing");
    let indent = tree.child(node, ns::WORD, "ind");
    let of = |element: Option<NodeId>, name| element.and_then(|node| length(tree, node, name));
    let auto = |name| match attribute(tree, spacing?, name)?.as_str() {
        "on" | "1" | "true" => Some(true),
        "off" | "0" | "false" => Some(false),
        _ => None,
    };
    let line = of(spacing, "line");
    let rule = spacing.and_then(|node| attribute(tree, node, "lineRule"));
    ParagraphFormat {
        alignment: alignment(tree, node),
        tabs,
        custom_tabs,
        space_before: of(spacing, "before"),
        space_after: of(spacing, "after"),
        auto_before: auto("beforeAutospacing"),
        auto_after: auto("afterAutospacing"),
        indent_start: of(indent, "start").or_else(|| of(indent, "left")),
        indent_end: of(indent, "end").or_else(|| of(indent, "right")),
        indent_first: of(indent, "hanging")
            .map(|value| -value)
            .or_else(|| of(indent, "firstLine")),
        line: line
            .filter(|value| *value > 0)
            .and_then(|value| match rule.as_deref() {
                Some("exact") => Some(LineSpacing::Exact(value)),
                Some("atLeast") => Some(LineSpacing::AtLeast(value)),
                None | Some("auto") => Some(LineSpacing::Multiple(value)),
                _ => None,
            }),
        page_break_before: toggle(tree, node, "pageBreakBefore"),
        keep_with_next: toggle(tree, node, "keepNext"),
        keep_lines: toggle(tree, node, "keepLines"),
        widow_control: toggle(tree, node, "widowControl"),
        fill: shading(tree, node),
        edges: edges(tree, node),
        contextual: toggle(tree, node, "contextualSpacing"),
    }
}

/// Список и уровень из `w:numPr`. Нулевой список отменяет список стиля.
pub(crate) fn list(tree: &XmlTree, node: NodeId) -> Option<(String, Option<u8>)> {
    let properties = tree.child(node, ns::WORD, "numPr")?;
    let level = child_value(tree, properties, "ilvl").and_then(|value| value.parse().ok());
    Some((child_value(tree, properties, "numId")?, level))
}
