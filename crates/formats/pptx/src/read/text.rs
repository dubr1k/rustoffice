//! Текст фигуры и оформление уровней.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::look::Context;
use ro_opc::ns;
use ro_slides::{
    Align, Anchor, BodyStyle, Bullet, Caps, Count, Digits, Flow, LINE_BREAK, Level, Marker,
    MarkerSize, Spacing, TabKind, TabStop, Tabs, TextParagraph, TextRun, TextStyle,
};

use super::links::Links;

use super::{flag, number};

/// Уровни `lvl1pPr`–`lvl9pPr`.
pub(super) fn levels(context: &Context<'_>, list: NodeId) -> Vec<Level> {
    let tree = context.tree;
    let default = tree
        .child(list, ns::DRAWING, "defPPr")
        .map(|node| level(context, node));
    let default = default.unwrap_or_default();
    (1..=9)
        .map(|at| {
            let node = tree.child(list, ns::DRAWING, &format!("lvl{at}pPr"));
            let own = node.map(|node| level(context, node)).unwrap_or_default();
            own.over(&default)
        })
        .collect()
}

fn level(context: &Context<'_>, node: NodeId) -> Level {
    let tree = context.tree;
    let style = tree
        .child(node, ns::DRAWING, "defRPr")
        .map(|node| text_style(context, node));
    Level {
        style: style.unwrap_or_default(),
        align: align(tree, node),
        bullet: bullet(tree, node),
        marker: marker(context, node),
        margin: number(tree, node, "marL"),
        indent: number(tree, node, "indent"),
        tabs: tabs(tree, node),
        line: spacing(tree, node, "lnSpc"),
        before: spacing(tree, node, "spcBef"),
        after: spacing(tree, node, "spcAft"),
    }
}

fn spacing(tree: &XmlTree, node: NodeId, name: &str) -> Option<Spacing> {
    let holder = tree.child(node, ns::DRAWING, name)?;
    let percent = tree.child(holder, ns::DRAWING, "spcPct");
    if let Some(node) = percent {
        return number(tree, node, "val").map(Spacing::Percent);
    }
    let exact = tree.child(holder, ns::DRAWING, "spcPts")?;
    number(tree, exact, "val").map(Spacing::Exact)
}

/// Шаг и позиции табуляции из свойств абзаца или уровня.
fn tabs(tree: &XmlTree, node: NodeId) -> Tabs {
    let list = tree.child(node, ns::DRAWING, "tabLst");
    let stops = list.map(|list| {
        let nodes = tree.children_named(list, ns::DRAWING, "tab");
        let mut stops: Vec<TabStop> = nodes
            .filter_map(|node| {
                Some(TabStop {
                    at: number(tree, node, "pos")?,
                    kind: match tree.attribute(node, "algn").as_deref() {
                        Some("ctr") => TabKind::Center,
                        Some("r") => TabKind::End,
                        Some("dec") => TabKind::Decimal,
                        _ => TabKind::Start,
                    },
                })
            })
            .collect();
        stops.sort_by_key(|stop| stop.at);
        stops
    });
    Tabs {
        step: number(tree, node, "defTabSz"),
        stops,
    }
}

fn align(tree: &XmlTree, node: NodeId) -> Option<Align> {
    Some(match tree.attribute(node, "algn")?.as_ref() {
        "ctr" => Align::Center,
        "r" => Align::End,
        "just" | "dist" | "justLow" => Align::Justify,
        _ => Align::Start,
    })
}

fn bullet(tree: &XmlTree, node: NodeId) -> Option<Option<Bullet>> {
    tree.elements(node)
        .find_map(|child| match tree.local_name(child) {
            "buNone" => Some(None),
            "buChar" => {
                let symbol = tree.attribute(child, "char")?;
                Some(Some(Bullet::Text(symbol.into_owned())))
            }
            "buBlip" => Some(Some(Bullet::Text("•".into()))),
            "buAutoNum" => {
                let kind = tree.attribute(child, "type").unwrap_or_default();
                let sample = match kind.as_ref() {
                    kind if kind.ends_with("ParenBoth") => "(%)",
                    kind if kind.ends_with("ParenR") => "%)",
                    kind if kind.ends_with("Plain") => "%",
                    _ => "%.",
                };
                let digits = match kind.as_ref() {
                    kind if kind.starts_with("alphaLc") => Digits::SmallLetters,
                    kind if kind.starts_with("alphaUc") => Digits::Letters,
                    kind if kind.starts_with("romanLc") => Digits::SmallRoman,
                    kind if kind.starts_with("romanUc") => Digits::Roman,
                    _ => Digits::Arabic,
                };
                let start = number(tree, child, "startAt").unwrap_or(1);
                Some(Some(Bullet::Number(Count {
                    digits,
                    start,
                    ..Count::from(sample)
                })))
            }
            _ => None,
        })
}

/// Цвет, размер и шрифт маркера.
fn marker(context: &Context<'_>, node: NodeId) -> Marker {
    let tree = context.tree;
    let child = |name: &str| tree.child(node, ns::DRAWING, name);
    let follows = |name: &str| child(name).is_some();
    let value = |name: &str| number(tree, child(name)?, "val");
    let size = value("buSzPct")
        .map(MarkerSize::Percent)
        .or_else(|| value("buSzPts").map(MarkerSize::Exact));
    let font = child("buFont").and_then(|node| tree.attribute(node, "typeface"));
    Marker {
        color: match child("buClr").and_then(|node| context.color_in(node)) {
            Some(color) => Some(Some(color)),
            None => follows("buClrTx").then_some(None),
        },
        size: match size {
            Some(size) => Some(Some(size)),
            None => follows("buSzTx").then_some(None),
        },
        font: match font {
            Some(name) => Some(Some(name.into_owned())),
            None => follows("buFontTx").then_some(None),
        },
    }
}

pub(crate) fn text_style(context: &Context<'_>, node: NodeId) -> TextStyle {
    let tree = context.tree;
    let fill = tree.child(node, ns::DRAWING, "solidFill");
    let latin = tree.child(node, ns::DRAWING, "latin");
    TextStyle {
        bold: flag(tree, node, "b"),
        italic: flag(tree, node, "i"),
        underline: tree.attribute(node, "u").map(|value| value != "none"),
        strike: tree
            .attribute(node, "strike")
            .map(|value| value != "noStrike"),
        baseline: number(tree, node, "baseline"),
        centipoints: number(tree, node, "sz"),
        color: fill.and_then(|node| context.color_in(node)),
        font: latin
            .and_then(|node| tree.attribute(node, "typeface"))
            .map(|name| name.into_owned())
            .filter(|name| !name.is_empty()),
        caps: tree
            .attribute(node, "cap")
            .map(|value| match value.as_ref() {
                "all" => Caps::All,
                "small" => Caps::Small,
                _ => Caps::None,
            }),
    }
}

pub(super) fn anchor(tree: &XmlTree, node: NodeId) -> Option<Anchor> {
    Some(match tree.attribute(node, "anchor")?.as_ref() {
        "ctr" => Anchor::Middle,
        "b" => Anchor::Bottom,
        _ => Anchor::Top,
    })
}

fn flow(tree: &XmlTree, node: NodeId) -> Option<Flow> {
    Some(match tree.attribute(node, "vert")?.as_ref() {
        "horz" => Flow::Horizontal,
        "vert270" => Flow::Up,
        _ => Flow::Down,
    })
}

/// Собственные свойства текстового тела, без цвета из стиля фигуры.
pub(super) fn body(context: &Context<'_>, body: NodeId) -> BodyStyle {
    let tree = context.tree;
    let list = tree.child(body, ns::DRAWING, "lstStyle");
    let properties = tree.child(body, ns::DRAWING, "bodyPr");
    let own = |node: Option<NodeId>| {
        node.filter(|node| tree.elements(*node).next().is_some())
            .map(|node| levels(context, node))
            .unwrap_or_default()
    };
    BodyStyle {
        levels: own(list),
        color: None,
        anchor: properties.and_then(|node| anchor(tree, node)),
        insets: ["lIns", "tIns", "rIns", "bIns"].map(|name| number(tree, properties?, name)),
        flow: properties.and_then(|node| flow(tree, node)),
        wraps: properties
            .and_then(|node| tree.attribute(node, "wrap"))
            .map(|wrap| wrap != "none"),
        shrinks: properties.and_then(|node| {
            let has = |name| tree.child(node, ns::DRAWING, name).is_some();
            match (has("normAutofit"), has("spAutoFit") || has("noAutofit")) {
                (true, _) => Some(true),
                (_, true) => Some(false),
                _ => None,
            }
        }),
        grows: properties.is_some_and(|node| tree.child(node, ns::DRAWING, "spAutoFit").is_some()),
    }
}

/// Сжатие, которое PowerPoint рассчитал при последней правке текста.
pub(super) fn body_shrink(tree: &XmlTree, body: NodeId) -> (u32, u32) {
    let properties = tree.child(body, ns::DRAWING, "bodyPr");
    let fit = properties.and_then(|node| tree.child(node, ns::DRAWING, "normAutofit"));
    fit.map_or((0, 0), |node| {
        let font = number(tree, node, "fontScale").unwrap_or(100_000);
        let line = number(tree, node, "lnSpcReduction").unwrap_or(0);
        (
            100_000_u32.saturating_sub(font).min(99_000),
            line.min(90_000),
        )
    })
}

/// Узлы участков абзаца в порядке чтения.
pub(crate) fn run_nodes(tree: &XmlTree, paragraph: NodeId) -> Vec<NodeId> {
    tree.elements(paragraph)
        .filter(|node| !matches!(tree.local_name(*node), "pPr" | "endParaRPr"))
        .collect()
}

/// Абзацы тела. Номера участков сквозные: по ним запись находит исходные узлы.
pub(crate) fn paragraphs(
    context: &Context<'_>,
    body: NodeId,
    links: Links<'_>,
) -> Vec<TextParagraph> {
    let tree = context.tree;
    let mut next = 0;
    tree.children_named(body, ns::DRAWING, "p")
        .enumerate()
        .map(|(index, node)| {
            let mut runs: Vec<TextRun> = run_nodes(tree, node)
                .into_iter()
                .map(|node| {
                    let origin = Some(next);
                    next += 1;
                    TextRun {
                        origin,
                        link: tree
                            .child(node, ns::DRAWING, "rPr")
                            .and_then(|node| links.read(tree, node)),
                        ..run(context, node)
                    }
                })
                .collect();
            // Пустой абзац помнит оформление, которым продолжится набор.
            let end = tree.child(node, ns::DRAWING, "endParaRPr");
            if let (true, Some(end)) = (runs.is_empty(), end) {
                let style = text_style(context, end);
                if style != TextStyle::default() {
                    runs.push(TextRun {
                        style,
                        ..TextRun::default()
                    });
                }
            }
            let properties = tree.child(node, ns::DRAWING, "pPr");
            TextParagraph {
                runs,
                level: properties
                    .and_then(|node| number::<u8>(tree, node, "lvl"))
                    .unwrap_or(0)
                    .min(8),
                align: properties.and_then(|node| align(tree, node)),
                bullet: properties.and_then(|node| bullet(tree, node)),
                marker: properties
                    .map(|node| marker(context, node))
                    .unwrap_or_default(),
                line: properties.and_then(|node| spacing(tree, node, "lnSpc")),
                before: properties.and_then(|node| spacing(tree, node, "spcBef")),
                after: properties.and_then(|node| spacing(tree, node, "spcAft")),
                margin: properties.and_then(|node| number(tree, node, "marL")),
                indent: properties.and_then(|node| number(tree, node, "indent")),
                tabs: properties.map(|node| tabs(tree, node)).unwrap_or_default(),
                origin: Some(index as u32),
            }
        })
        .collect()
}

fn run(context: &Context<'_>, node: NodeId) -> TextRun {
    let tree = context.tree;
    let style = tree
        .child(node, ns::DRAWING, "rPr")
        .map(|node| text_style(context, node))
        .unwrap_or_default();
    let known = tree.namespace(node) == ns::DRAWING;
    let text = || {
        let nodes = tree.children_named(node, ns::DRAWING, "t");
        nodes.map(|text| tree.text(text)).collect::<String>()
    };
    match tree.local_name(node) {
        "r" if known => TextRun {
            text: text().replace(['\n', '\r'], " "),
            style,
            ..TextRun::default()
        },
        "br" if known => TextRun {
            text: LINE_BREAK.to_string(),
            style,
            ..TextRun::default()
        },
        "fld" if known => TextRun {
            text: text(),
            style,
            locked: true,
            date_format: tree
                .attribute(node, "type")
                .and_then(|kind| {
                    kind.strip_prefix("datetime")?
                        .parse::<u8>()
                        .ok()?
                        .checked_sub(1)
                })
                .filter(|n| *n <= 12),
            is_number: tree.attribute(node, "type").as_deref() == Some("slidenum"),
            ..TextRun::default()
        },
        // Формулы и незнакомые узлы: видимый текст без права правки.
        _ => TextRun {
            text: tree
                .descendants(node)
                .filter(|child| tree.local_name(*child) == "t")
                .map(|child| tree.text(child))
                .collect(),
            style,
            locked: true,
            ..TextRun::default()
        },
    }
}
