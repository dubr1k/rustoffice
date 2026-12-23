//! Свойства символов и абзацев.

use ro_codecs::xml::NodeId;
use ro_manuscript::{
    Align, Edge, Leading, Line, NO_LIST, ParagraphLook, Script, Stroke, Tab, TabAlign, TextLook,
    Underline,
};
use ro_opc::ns;

use super::{Part, Reader};

/// Промежуток «авто» между абзацами: 14 пунктов, как на веб-странице.
const AUTO: i32 = 280;

/// Шрифты темы для заголовков и текста.
#[derive(Debug, Default)]
pub(super) struct ThemeFonts {
    major: Option<String>,
    minor: Option<String>,
}

impl ThemeFonts {
    pub fn read(part: Option<&Part>) -> Self {
        let Some(part) = part else {
            return Self::default();
        };
        let tree = &part.tree;
        let font = |name: &str| {
            let mut found = tree.descendants_named(tree.root(), ns::DRAWING, name);
            let latin = tree.child(found.next()?, ns::DRAWING, "latin")?;
            let face = tree.attribute(latin, "typeface")?.into_owned();
            (!face.is_empty()).then_some(face)
        };
        Self {
            major: font("majorFont"),
            minor: font("minorFont"),
        }
    }

    fn named(&self, name: &str) -> Option<String> {
        match name.starts_with("major") {
            true => self.major.clone(),
            false => self.minor.clone(),
        }
    }
}

pub(super) fn color(text: &str) -> Option<[u8; 3]> {
    let text = text.trim_start_matches('#');
    if text.len() != 6 || !text.is_ascii() {
        return None;
    }
    let number = u32::from_str_radix(text, 16).ok()?;
    let [_, red, green, blue] = number.to_be_bytes();
    Some([red, green, blue])
}

/// Шестнадцать цветов маркера.
fn highlight(name: &str) -> Option<[u8; 3]> {
    Some(match name {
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
    })
}

impl Part {
    /// Заливка из `shd`.
    pub(super) fn fill(&self, node: NodeId) -> Option<[u8; 3]> {
        let shade = self.child(node, "shd")?;
        // Сплошной узор закрашивает цветом узора, а не фона.
        let name = match self.attribute(shade, "val").as_deref() {
            Some("solid") => "color",
            _ => "fill",
        };
        color(&self.attribute(shade, name)?)
    }

    pub(super) fn edge(&self, node: NodeId, names: &[&str]) -> Option<Edge> {
        let node = names.iter().find_map(|name| self.child(node, name))?;
        let value = self.attribute(node, "val")?;
        let stroke = match value.as_str() {
            "nil" | "none" => {
                return Some(Edge::default());
            }
            "thick" => Stroke::Thick,
            "double" | "triple" => Stroke::Double,
            "dotted" => Stroke::Dotted,
            "dashed" | "dashSmallGap" | "dotDash" | "dotDotDash" => Stroke::Dashed,
            _ => Stroke::Single,
        };
        Some(Edge {
            stroke,
            width: self.number(node, "sz").unwrap_or(4).max(1),
            color: self.attribute(node, "color").as_deref().and_then(color),
            space: self.number(node, "space").unwrap_or_default(),
        })
    }

    pub(super) fn align(&self, node: NodeId) -> Option<Align> {
        Some(match self.value(node, "jc")?.as_str() {
            "center" => Align::Center,
            "right" | "end" => Align::End,
            "both" | "distribute" => Align::Justify,
            _ => Align::Start,
        })
    }
}

impl Reader<'_> {
    /// Свойства из `rPr`.
    pub(super) fn text_look(&self, part: &Part, node: NodeId) -> TextLook {
        let number = |name: &str| part.value(node, name)?.trim().parse::<i32>().ok();
        let length = |name: &str| part.length(part.child(node, name)?, "val");
        let font = part.child(node, "rFonts").and_then(|fonts| {
            let named = part
                .attribute(fonts, "ascii")
                .or_else(|| part.attribute(fonts, "hAnsi"));
            named.or_else(|| {
                let theme = part.attribute(fonts, "asciiTheme");
                let theme = theme.or_else(|| part.attribute(fonts, "hAnsiTheme"))?;
                self.fonts.named(&theme)
            })
        });
        let background = match part.value(node, "highlight") {
            Some(name) => highlight(&name),
            None => part.fill(node),
        };
        TextLook {
            style: part.value(node, "rStyle"),
            font,
            half_points: number("sz").map(|size| size.clamp(2, 3276) as u16),
            bold: part.flag(node, "b"),
            italic: part.flag(node, "i"),
            underline: part.value(node, "u").map(|name| underline(&name)),
            strike: part.flag(node, "strike"),
            double_strike: part.flag(node, "dstrike"),
            caps: part.flag(node, "caps"),
            small_caps: part.flag(node, "smallCaps"),
            hidden: part.flag(node, "vanish"),
            script: part
                .value(node, "vertAlign")
                .map(|name| match name.as_str() {
                    "superscript" => Script::Above,
                    "subscript" => Script::Below,
                    _ => Script::Normal,
                }),
            color: part.value(node, "color").as_deref().and_then(color),
            background,
            spacing: length("spacing"),
            raise: number("position"),
            language: part.value(node, "lang"),
            revision: None,
        }
    }

    /// Свойства из `pPr`.
    pub(super) fn paragraph_look(&self, part: &Part, node: NodeId) -> ParagraphLook {
        let spacing = part.child(node, "spacing");
        let space = |name: &str| part.length(spacing?, name);
        let autos = autos(part, node).map(|own| own == Some(true));
        let indent = part.child(node, "ind");
        let side = |names: [&str; 2]| {
            let mut names = names.iter();
            names.find_map(|name| part.length(indent?, name))
        };
        let hanging = side(["hanging", "hanging"]).map(|value| -value);
        let edges = part.child(node, "pBdr");
        let edge = |names: &[&str]| part.edge(edges?, names);
        let tabs = part.child(node, "tabs");
        let tabs = tabs.into_iter().flat_map(|tabs| part.tree.elements(tabs));
        let outline = part.value(node, "outlineLvl");
        ParagraphLook {
            align: part.align(node),
            before: if autos[0] {
                Some(AUTO)
            } else {
                space("before")
            },
            after: if autos[1] { Some(AUTO) } else { space("after") },
            start: side(["left", "start"]),
            end: side(["right", "end"]),
            first: hanging.or_else(|| side(["firstLine", "firstLine"])),
            leading: space("line").map(|value| {
                match part
                    .attribute(spacing.unwrap_or(node), "lineRule")
                    .as_deref()
                {
                    Some("exact") => Leading::Exactly(value),
                    Some("atLeast") => Leading::AtLeast(value),
                    _ => Leading::Lines(value),
                }
            }),
            tabs: tabs.filter_map(|node| tab(part, node)).collect(),
            page_break: part.flag(node, "pageBreakBefore"),
            keep_next: part.flag(node, "keepNext"),
            keep_lines: part.flag(node, "keepLines"),
            widow_control: part.flag(node, "widowControl"),
            contextual: part.flag(node, "contextualSpacing"),
            edges: [
                edge(&["top"]),
                edge(&["right", "end"]),
                edge(&["bottom"]),
                edge(&["left", "start"]),
            ],
            fill: part.fill(node),
            outline: outline.and_then(|level| level.trim().parse().ok()),
            list: self.list(part, node),
        }
    }

    fn list(&self, part: &Part, node: NodeId) -> Option<(usize, u8)> {
        let node = part.child(node, "numPr")?;
        let id = part.value(node, "numId")?;
        let level = part.value(node, "ilvl");
        let level = level.and_then(|level| level.trim().parse().ok());
        match self.lists.get(&id) {
            Some(list) => Some((*list, level.unwrap_or_default())),
            None => (id.trim() == "0").then_some((NO_LIST, 0)),
        }
    }
}

/// Включены ли промежутки «авто» до и после абзаца.
pub(super) fn autos(part: &Part, node: NodeId) -> [Option<bool>; 2] {
    let spacing = part.child(node, "spacing");
    ["beforeAutospacing", "afterAutospacing"].map(|name| {
        let own = part.attribute(spacing?, name)?;
        Some(matches!(own.as_str(), "1" | "true" | "on"))
    })
}

fn underline(name: &str) -> Underline {
    match name {
        "none" => Underline::None,
        "words" => Underline::Words,
        "double" => Underline::Double,
        "thick" => Underline::Thick,
        name if name.starts_with("dotted") => Underline::Dotted,
        name if name.starts_with("wav") => Underline::Wave,
        name if name.starts_with("da") || name.starts_with("dot") => Underline::Dashed,
        _ => Underline::Single,
    }
}

fn tab(part: &Part, node: NodeId) -> Option<Tab> {
    let align = match part.attribute(node, "val")?.as_str() {
        "clear" | "bar" => return None,
        "center" => TabAlign::Center,
        "right" | "end" => TabAlign::End,
        "decimal" => TabAlign::Decimal,
        _ => TabAlign::Start,
    };
    let leader = match part.attribute(node, "leader").as_deref() {
        Some("dot" | "middleDot") => Line::Dots,
        Some("hyphen") => Line::Dashes,
        Some("underscore" | "heavy") => Line::Solid,
        _ => Line::None,
    };
    Some(Tab {
        place: part.length(node, "pos")?,
        align,
        leader,
    })
}
