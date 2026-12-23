//! Текст фигуры в записи DrawingML.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_figures::{Anchor, BREAK, Body, Flow, Paragraph, Run, Side, Style};
use ro_opc::ns;
use ro_shapes::{Color, Fill};

use crate::children::{Children, FILLS, RUN};
use crate::look::{Context, color_xml, number};

const INSETS: [&str; 4] = ["lIns", "tIns", "rIns", "bIns"];

/// Поля, привязка и направление из `bodyPr`.
pub(super) fn properties(tree: &XmlTree, node: Option<NodeId>) -> Body {
    let mut body = Body::default();
    let Some(node) = node else {
        return body;
    };
    for (name, inset) in INSETS.iter().zip(&mut body.insets) {
        *inset = number(tree, node, name).unwrap_or(*inset);
    }
    body.anchor = match tree.attribute(node, "anchor").as_deref() {
        Some("ctr") => Anchor::Middle,
        Some("b") => Anchor::Bottom,
        _ => Anchor::Top,
    };
    body.wraps = tree.attribute(node, "wrap").as_deref() != Some("none");
    body.flow = match tree.attribute(node, "vert").as_deref() {
        Some("vert" | "eaVert") => Flow::Down,
        Some("vert270") => Flow::Up,
        _ => Flow::Horizontal,
    };
    body
}

/// Текст из `txBody`. `color` задаёт стиль фигуры.
pub(crate) fn body(context: &Context<'_>, node: NodeId, size: u32, color: Option<&Color>) -> Body {
    let tree = context.tree;
    let base = Style {
        color: color.cloned(),
        ..Style::sized(size)
    };
    let levels = tree.child(node, ns::DRAWING, "lstStyle");
    let paragraphs = tree.children_named(node, ns::DRAWING, "p");
    let paragraphs = paragraphs.map(|node| paragraph(context, node, levels, &base));
    Body {
        paragraphs: paragraphs.collect(),
        ..properties(tree, tree.child(node, ns::DRAWING, "bodyPr"))
    }
}

fn paragraph(
    context: &Context<'_>,
    node: NodeId,
    levels: Option<NodeId>,
    base: &Style,
) -> Paragraph {
    let tree = context.tree;
    let own = tree.child(node, ns::DRAWING, "pPr");
    let level = own.and_then(|own| number::<u8>(tree, own, "lvl"));
    let name = format!("lvl{}pPr", level.unwrap_or(0).min(8) + 1);
    let level = levels.and_then(|levels| tree.child(levels, ns::DRAWING, &name));
    let base = level
        .and_then(|level| tree.child(level, ns::DRAWING, "defRPr"))
        .map_or_else(|| base.clone(), |node| style(context, node, base));
    let side = own
        .and_then(|own| tree.attribute(own, "algn"))
        .or_else(|| tree.attribute(level?, "algn"));
    let side = match side.as_deref() {
        Some("ctr") => Side::Center,
        Some("r") => Side::End,
        Some("just" | "dist" | "justLow") => Side::Justify,
        _ => Side::Start,
    };
    let styled = |node: NodeId, name: &str| {
        let own = tree.child(node, ns::DRAWING, name);
        own.map_or_else(|| base.clone(), |own| style(context, own, &base))
    };
    let runs = runs(tree, node).into_iter().map(|node| {
        let text = match tree.local_name(node) {
            "br" => BREAK.to_string(),
            _ => tree
                .child(node, ns::DRAWING, "t")
                .map_or_else(String::new, |text| tree.text(text)),
        };
        Run {
            text,
            style: styled(node, "rPr"),
        }
    });
    Paragraph::new(side, runs.collect(), styled(node, "endParaRPr"))
}

/// Участки абзаца в том же порядке, в каком их хранит модель.
fn runs(tree: &XmlTree, paragraph: NodeId) -> Vec<NodeId> {
    let known = |node: &NodeId| matches!(tree.local_name(*node), "r" | "br" | "fld");
    tree.elements(paragraph).filter(known).collect()
}

fn style(context: &Context<'_>, node: NodeId, base: &Style) -> Style {
    let tree = context.tree;
    let is_on = |name| {
        let value = tree.attribute(node, name)?;
        Some(matches!(value.as_ref(), "1" | "true"))
    };
    let drawn = |name, base| {
        let value = tree.attribute(node, name);
        value.map_or(base, |value| !matches!(value.as_ref(), "none" | "noStrike"))
    };
    let color = match context.fill(node) {
        Some(Fill::Solid(color)) => Some(color),
        // Градиент букв показывается своим первым цветом.
        Some(Fill::Gradient(own)) => own.stops.first().map(|stop| stop.color.clone()),
        _ => None,
    };
    let font = tree.child(node, ns::DRAWING, "latin");
    let font = font.and_then(|node| tree.attribute(node, "typeface"));
    Style {
        size: number(tree, node, "sz").unwrap_or(base.size),
        bold: is_on("b").unwrap_or(base.bold),
        italic: is_on("i").unwrap_or(base.italic),
        underline: drawn("u", base.underline),
        strike: drawn("strike", base.strike),
        color: color.or_else(|| base.color.clone()),
        font: font
            .map(|font| font.into_owned())
            .or_else(|| base.font.clone()),
    }
}

fn side_name(side: Side) -> &'static str {
    match side {
        Side::Start => "l",
        Side::Center => "ctr",
        Side::End => "r",
        Side::Justify => "just",
    }
}

fn anchor_name(anchor: Anchor) -> &'static str {
    match anchor {
        Anchor::Top => "t",
        Anchor::Middle => "ctr",
        Anchor::Bottom => "b",
    }
}

/// `bodyPr` новой фигуры. `tag` — имя элемента вместе с префиксом.
pub fn body_properties_xml(body: &Body, tag: &str) -> String {
    let flow = match body.flow {
        Flow::Horizontal => "",
        Flow::Down => " vert=\"vert\"",
        Flow::Up => " vert=\"vert270\"",
    };
    let wrap = if body.wraps { "square" } else { "none" };
    let insets = INSETS.iter().zip(body.insets);
    let insets: String = insets
        .map(|(name, inset)| format!(" {name}=\"{inset}\""))
        .collect();
    let anchor = anchor_name(body.anchor);
    format!("<{tag}{flow} wrap=\"{wrap}\"{insets} rtlCol=\"0\" anchor=\"{anchor}\"/>")
}

/// Переносит изменения в прежний `bodyPr`.
pub fn change_body_properties(
    tree: &XmlTree,
    node: NodeId,
    (old, new): (&Body, &Body),
    patch: &mut Patch,
) {
    if old.anchor != new.anchor {
        patch.set_attribute(tree, node, "anchor", Some(anchor_name(new.anchor)));
    }
}

fn run_attributes(style: &Style) -> [(&'static str, String); 5] {
    let flag = |is_on: bool| if is_on { "1" } else { "0" }.to_owned();
    let line = if style.underline { "sng" } else { "none" };
    let strike = if style.strike {
        "sngStrike"
    } else {
        "noStrike"
    };
    [
        ("sz", style.size.to_string()),
        ("b", flag(style.bold)),
        ("i", flag(style.italic)),
        ("u", line.to_owned()),
        ("strike", strike.to_owned()),
    ]
}

fn paint_xml(style: &Style, p: &str) -> String {
    style.color.as_ref().map_or(String::new(), |color| {
        format!("<{p}solidFill>{}</{p}solidFill>", color_xml(color, p))
    })
}

fn font_xml(style: &Style, p: &str) -> String {
    let font = style.font.as_deref().unwrap_or("+mn-lt");
    format!("<{p}latin typeface=\"{}\"/>", escape_attribute(font))
}

fn style_xml(style: &Style, p: &str, name: &str) -> String {
    let attributes: String = run_attributes(style)
        .iter()
        .map(|(name, value)| format!(" {name}=\"{value}\""))
        .collect();
    let (paint, font) = (paint_xml(style, p), font_xml(style, p));
    let font = if style.font.is_some() { &font } else { "" };
    format!("<{p}{name}{attributes}>{paint}{font}</{p}{name}>")
}

fn change_style(
    tree: &XmlTree,
    node: NodeId,
    (old, new): (&Style, &Style),
    p: &str,
    patch: &mut Patch,
) {
    let pairs = run_attributes(old).into_iter().zip(run_attributes(new));
    for ((name, old), (_, new)) in pairs {
        if old != new {
            patch.set_attribute(tree, node, name, Some(&new));
        }
    }
    let mut children = Children::new(tree, node, RUN);
    if old.color != new.color {
        children.set(FILLS, paint_xml(new, p));
    }
    if old.font != new.font {
        children.set(&["latin"], font_xml(new, p));
    }
    children.write(patch);
}

/// Прежнее оформление участка: его запись и прочитанное значение.
type Sample<'a> = Option<(NodeId, &'a Style)>;

/// Свойства нового участка. Из образца остаются ссылка и всё, чего нет в
/// модели.
fn like(tree: &XmlTree, sample: Sample<'_>, style: &Style, p: &str) -> String {
    let copied = sample.and_then(|(node, old)| {
        let mut patch = Patch::new();
        change_style(tree, node, (old, style), p, &mut patch);
        patch.apply_within(tree.source(), tree.span(node)).ok()
    });
    copied.unwrap_or_else(|| style_xml(style, p, "rPr"))
}

fn paragraph_xml(
    paragraph: &Paragraph,
    source: Option<(&XmlTree, NodeId, &Paragraph)>,
    p: &str,
) -> String {
    let side = side_name(paragraph.side);
    let head = source.and_then(|(tree, node, old)| {
        let own = tree.child(node, ns::DRAWING, "pPr")?;
        let mut patch = Patch::new();
        if old.side != paragraph.side {
            patch.set_attribute(tree, own, "algn", Some(side));
        }
        patch.apply_within(tree.source(), tree.span(own)).ok()
    });
    let mut output = format!("<{p}p>");
    output.push_str(&head.unwrap_or_else(|| format!("<{p}pPr algn=\"{side}\"/>")));
    let known = source.map_or_else(Vec::new, |(tree, node, _)| runs(tree, node));
    for (index, run) in paragraph.runs.iter().enumerate() {
        let properties = match source {
            Some((tree, _, old)) => {
                let at = index.min(known.len().saturating_sub(1));
                let sample = known.get(at).zip(old.runs.get(at));
                let sample = sample.and_then(|(node, run)| {
                    let own = tree.child(*node, ns::DRAWING, "rPr")?;
                    Some((own, &run.style))
                });
                like(tree, sample, &run.style, p)
            }
            None => style_xml(&run.style, p, "rPr"),
        };
        for (index, line) in run.text.split(BREAK).enumerate() {
            if index > 0 {
                output.push_str(&format!("<{p}br>{properties}</{p}br>"));
            }
            if !line.is_empty() {
                let line = escape_text(line);
                output.push_str(&format!("<{p}r>{properties}<{p}t>{line}</{p}t></{p}r>"));
            }
        }
    }
    if paragraph.runs.is_empty() {
        output.push_str(&style_xml(&paragraph.mark, p, "endParaRPr"));
    }
    output.push_str(&format!("</{p}p>"));
    output
}

/// `bodyPr`, `lstStyle` и абзацы новой фигуры.
pub fn text_xml(body: &Body, p: &str) -> String {
    let paragraphs = body.paragraphs.iter();
    let paragraphs: String = paragraphs.map(|own| paragraph_xml(own, None, p)).collect();
    let properties = body_properties_xml(body, &format!("{p}bodyPr"));
    format!("{properties}<{p}lstStyle/>{paragraphs}")
}

/// Переносит изменения в прежний `txBody`. Нетронутые абзацы и участки
/// остаются своей исходной записью.
pub fn change_text(tree: &XmlTree, node: NodeId, (old, new): (&Body, &Body), patch: &mut Patch) {
    if let Some(own) = tree.child(node, ns::DRAWING, "bodyPr") {
        change_body_properties(tree, own, (old, new), patch);
    }
    let p = tree.prefix_for(node, ns::DRAWING);
    let p = p.unwrap_or_else(|| "a:".to_owned());
    let nodes: Vec<NodeId> = tree.children_named(node, ns::DRAWING, "p").collect();
    let source = |index: usize| {
        let node = *nodes.get(index)?;
        Some((tree, node, old.paragraphs.get(index)?))
    };
    let last = nodes.len().saturating_sub(1);
    let mut tail = String::new();
    for (index, paragraph) in new.paragraphs.iter().enumerate() {
        let Some((_, node, known)) = source(index) else {
            tail.push_str(&paragraph_xml(paragraph, source(last), &p));
            continue;
        };
        if known == paragraph {
            continue;
        }
        let is_restyled = known.runs.len() == paragraph.runs.len()
            && !paragraph.runs.is_empty()
            && known.text() == paragraph.text();
        match is_restyled {
            true => restyle(tree, node, (known, paragraph), &p, patch),
            false => {
                let xml = paragraph_xml(paragraph, source(index), &p);
                patch.replace(tree.span(node), xml);
            }
        }
    }
    for extra in nodes.iter().skip(new.paragraphs.len()) {
        patch.delete(tree.span(*extra));
    }
    let end = nodes.last().map(|node| tree.span(*node).end);
    if let Some(end) = end.or_else(|| tree.inner(node).map(|inner| inner.end)) {
        patch.insert(end, tail);
    }
}

/// Меняет оформление абзаца, текст которого прежний.
fn restyle(
    tree: &XmlTree,
    node: NodeId,
    (old, new): (&Paragraph, &Paragraph),
    p: &str,
    patch: &mut Patch,
) {
    if old.side != new.side {
        let side = side_name(new.side);
        match tree.child(node, ns::DRAWING, "pPr") {
            Some(own) => patch.set_attribute(tree, own, "algn", Some(side)),
            None => patch.insert(
                tree.open_tag(node).end,
                format!("<{p}pPr algn=\"{side}\"/>"),
            ),
        }
    }
    let pairs = old.runs.iter().zip(&new.runs);
    for (node, (old, new)) in runs(tree, node).into_iter().zip(pairs) {
        if old.style == new.style {
            continue;
        }
        match tree.child(node, ns::DRAWING, "rPr") {
            Some(own) => change_style(tree, own, (&old.style, &new.style), p, patch),
            None if tree.is_self_closed(node) => {
                let name = tree.qualified_name(node);
                let style = style_xml(&new.style, p, "rPr");
                patch.replace(tree.span(node), format!("<{name}>{style}</{name}>"));
            }
            None => patch.insert(tree.open_tag(node).end, style_xml(&new.style, p, "rPr")),
        }
    }
}
