//! Изменённые абзацы фигуры.

use std::collections::BTreeMap;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_drawing::look::color_xml;
use ro_opc::ns;
use ro_slides::{
    Align, Bullet, Digits, LINE_BREAK, Level, Marker, MarkerSize, Spacing, TabKind, Tabs,
    TextParagraph, TextRun, TextStyle,
};

use super::links::LinkTable;
use super::style::properties;
use crate::read::text::run_nodes;
use ro_drawing::children::{Children, PARAGRAPH};

struct TextWriter<'a> {
    tree: &'a XmlTree,
    /// Префикс DrawingML с двоеточием.
    p: String,
    paragraphs: Vec<NodeId>,
    origin: &'a [TextParagraph],
    /// Узел участка, номер его абзаца и прочитанный из него текст.
    runs: Vec<(NodeId, usize, TextRun)>,
    links: &'a LinkTable,
    /// Конец тела: сюда пишется текст, если абзацев не было.
    end: Option<usize>,
}

pub(super) fn write(
    tree: &XmlTree,
    body: NodeId,
    origin: &[TextParagraph],
    text: &[TextParagraph],
    links: &LinkTable,
    patch: &mut Patch,
) {
    let paragraphs: Vec<NodeId> = tree.children_named(body, ns::DRAWING, "p").collect();
    let nodes = paragraphs
        .iter()
        .enumerate()
        .flat_map(|(at, node)| run_nodes(tree, *node).into_iter().map(move |run| (run, at)));
    let known = origin
        .iter()
        .flat_map(|paragraph| paragraph.runs.iter().cloned());
    let writer = TextWriter {
        tree,
        p: tree.prefix_for(body, ns::DRAWING).unwrap_or_default(),
        runs: nodes
            .zip(known)
            .map(|((node, at), run)| (node, at, run))
            .collect(),
        origin,
        paragraphs,
        links,
        end: tree.inner(body).map(|inner| inner.end),
    };
    writer.body(origin, text, patch);
}

impl TextWriter<'_> {
    fn body(&self, origin: &[TextParagraph], text: &[TextParagraph], patch: &mut Patch) {
        let mut next = 0;
        let mut added = String::new();
        let mut place = None;
        let mut kept = vec![false; self.paragraphs.len()];
        for paragraph in text {
            let own = paragraph.origin.map(|at| at as usize);
            match own.filter(|at| *at >= next && *at < self.paragraphs.len()) {
                Some(at) => {
                    next = at + 1;
                    kept[at] = true;
                    let span = self.tree.span(self.paragraphs[at]);
                    if !added.is_empty() {
                        let at = place.unwrap_or(span.start);
                        patch.insert(at, std::mem::take(&mut added));
                    }
                    place = Some(span.end);
                    if *paragraph != origin[at] {
                        self.update(at, &origin[at], paragraph, patch);
                    }
                }
                None => added.push_str(&self.create(paragraph)),
            }
        }
        for (node, _) in self
            .paragraphs
            .iter()
            .zip(&kept)
            .filter(|(_, kept)| !**kept)
        {
            patch.delete(self.tree.span(*node));
        }
        if !added.is_empty() {
            let first = self
                .paragraphs
                .first()
                .map(|node| self.tree.span(*node).start);
            if let Some(at) = place.or(first).or(self.end) {
                patch.insert(at, added);
            }
        }
    }

    fn at(&self, node: Option<NodeId>) -> Option<(&XmlTree, NodeId)> {
        node.map(|node| (self.tree, node))
    }

    fn source(&self, run: &TextRun) -> Option<&(NodeId, usize, TextRun)> {
        self.runs.get(run.origin? as usize)
    }

    fn update(&self, at: usize, origin: &TextParagraph, new: &TextParagraph, patch: &mut Patch) {
        let tree = self.tree;
        let node = self.paragraphs[at];
        let own = |run: &TextRun| self.source(run).is_some_and(|(_, owner, _)| *owner == at);
        let ordered = new
            .runs
            .iter()
            .filter(|run| own(run))
            .filter_map(|run| run.origin)
            .is_sorted();
        let Some(inner) = tree.inner(node).filter(|_| ordered) else {
            patch.replace(tree.span(node), self.create(new));
            return;
        };
        let mut leading = String::new();
        let mut output: BTreeMap<u32, (usize, String)> = BTreeMap::new();
        let mut current = None;
        for run in &new.runs {
            if own(run) {
                current = run.origin;
            }
            match current {
                Some(origin) => {
                    let slot = output.entry(origin).or_default();
                    slot.0 += 1;
                    slot.1.push_str(&self.run(run));
                }
                None => leading.push_str(&self.run(run)),
            }
        }
        for (index, (node, owner, known)) in self.runs.iter().enumerate() {
            if *owner != at {
                continue;
            }
            let index = index as u32;
            let Some((count, xml)) = output.get(&index) else {
                patch.delete(tree.span(*node));
                continue;
            };
            if xml == tree.raw(*node) {
                continue;
            }
            let run = new.runs.iter().find(|run| run.origin == Some(index));
            let text = run.filter(|run| *count == 1 && run.style == known.style && !run.locked);
            let target = tree
                .child(*node, ns::DRAWING, "t")
                .and_then(|node| tree.inner(node));
            match (text, target) {
                // Меняется единственный текстовый узел.
                (Some(run), Some(target)) if is_plain(&run.text) => {
                    patch.replace(target, escape_text(&run.text));
                }
                _ => patch.replace(tree.span(*node), xml.clone()),
            }
        }
        let known = tree.child(node, ns::DRAWING, "pPr");
        self.paragraph_properties(known, origin, new, inner.start, patch);
        if !leading.is_empty() {
            let at = known.map_or(inner.start, |node| tree.span(node).end);
            patch.insert(at, leading);
        }
        let end = tree.child(node, ns::DRAWING, "endParaRPr");
        if end.is_none() && new.is_empty() {
            patch.insert(inner.end, self.end_properties(new));
        }
    }

    fn paragraph_properties(
        &self,
        node: Option<NodeId>,
        origin: &TextParagraph,
        new: &TextParagraph,
        start: usize,
        patch: &mut Patch,
    ) {
        match node {
            Some(node) => change_paragraph(self.tree, node, &self.p, origin, new, patch),
            None => patch.insert(start, paragraph_xml(&self.p, origin, new)),
        }
    }

    /// Новый абзац. Свойства берутся у того, от которого отделён его текст.
    fn create(&self, paragraph: &TextParagraph) -> String {
        let tree = self.tree;
        let template = paragraph
            .runs
            .iter()
            .find_map(|run| self.source(run))
            .map(|(_, owner, _)| *owner)
            .unwrap_or(self.paragraphs.len().saturating_sub(1));
        let part = |name: &str| {
            let node = self.paragraphs.get(template)?;
            tree.child(*node, ns::DRAWING, name)
        };
        let raw = |node: Option<NodeId>| node.map(|node| tree.raw(node)).unwrap_or_default();
        let empty = TextParagraph::default();
        let known = self.origin.get(template).unwrap_or(&empty);
        let properties = match part("pPr") {
            Some(node) => {
                let mut patch = Patch::new();
                change_paragraph(tree, node, &self.p, known, paragraph, &mut patch);
                let span = tree.span(node);
                patch
                    .apply_within(tree.source(), span)
                    .unwrap_or_else(|_| tree.raw(node).to_owned())
            }
            None => paragraph_xml(&self.p, known, paragraph),
        };
        let runs: String = paragraph.runs.iter().map(|run| self.run(run)).collect();
        let end = match part("endParaRPr") {
            None if runs.is_empty() => self.end_properties(paragraph),
            node => raw(node).to_owned(),
        };
        let p = &self.p;
        format!("<{p}p>{properties}{runs}{end}</{p}p>")
    }

    /// Оформление пустого абзаца: им продолжится набор текста.
    fn end_properties(&self, paragraph: &TextParagraph) -> String {
        let Some(run) = paragraph.runs.first() else {
            return String::new();
        };
        let known = self.source(run);
        let node = known.and_then(|(node, ..)| self.tree.child(*node, ns::DRAWING, "rPr"));
        let style = known.map(|(.., run)| run.style.clone()).unwrap_or_default();
        properties(self.at(node), &self.p, "endParaRPr", &style, &run.style)
    }

    fn run(&self, run: &TextRun) -> String {
        let tree = self.tree;
        let p = &self.p;
        let known = self.source(run);
        if let Some((node, _, origin)) = known {
            if origin.text == run.text && origin.style == run.style {
                return tree.raw(*node).to_owned();
            }
            if run.locked {
                return self.restyled(*node, origin, run);
            }
        }
        let node = known.and_then(|(node, ..)| tree.child(*node, ns::DRAWING, "rPr"));
        let style = known.map(|(.., run)| run.style.clone()).unwrap_or_default();
        let mut properties = properties(self.at(node), p, "rPr", &style, &run.style);
        if known.is_none() {
            properties = self.links.add(run.link.as_ref(), properties, p, "rPr");
        }
        let mut output = String::new();
        for (index, line) in run.text.split(LINE_BREAK).enumerate() {
            if index > 0 {
                output.push_str(&format!("<{p}br>{properties}</{p}br>"));
            }
            if !line.is_empty() {
                let text = escape_text(line);
                output.push_str(&format!("<{p}r>{properties}<{p}t>{text}</{p}t></{p}r>"));
            }
        }
        output
    }

    /// Поле с новым оформлением или номером. Формулы своего вида не меняют.
    fn restyled(&self, node: NodeId, from: &TextRun, to: &TextRun) -> String {
        let tree = self.tree;
        let raw = tree.raw(node).to_owned();
        if !tree.is(node, ns::DRAWING, "fld") {
            return raw;
        }
        let Some(inner) = tree.inner(node) else {
            return raw;
        };
        let mut patch = Patch::new();
        if from.style != to.style {
            let known = tree.child(node, ns::DRAWING, "rPr");
            let xml = properties(self.at(known), &self.p, "rPr", &from.style, &to.style);
            match known {
                Some(known) => patch.replace(tree.span(known), xml),
                None => patch.insert(inner.start, xml),
            }
        }
        let text = tree.child(node, ns::DRAWING, "t");
        if let Some(place) = text.and_then(|text| tree.inner(text))
            && from.text != to.text
        {
            patch.replace(place, escape_text(&to.text));
        }
        let span = tree.span(node);
        patch.apply_within(tree.source(), span).unwrap_or(raw)
    }
}

type Attributes = Vec<(&'static str, Option<String>)>;
/// Какие элементы заменить и чем.
type Elements = Vec<(Vec<&'static str>, String)>;

/// Различия свойств абзаца: атрибуты и элементы с их именами.
fn differences(p: &str, origin: &TextParagraph, new: &TextParagraph) -> (Attributes, Elements) {
    let mut attributes = Vec::new();
    if origin.align != new.align {
        let align = new.align.map(|align| align_name(align).to_owned());
        attributes.push(("algn", align));
    }
    if origin.level != new.level {
        attributes.push(("lvl", (new.level > 0).then(|| new.level.to_string())));
    }
    if origin.margin != new.margin {
        attributes.push(("marL", new.margin.map(|value| value.to_string())));
    }
    if origin.indent != new.indent {
        attributes.push(("indent", new.indent.map(|value| value.to_string())));
    }
    if origin.tabs.step != new.tabs.step {
        let step = new.tabs.step.map(|value| value.to_string());
        attributes.push(("defTabSz", step));
    }
    let mut elements = Vec::new();
    let spacings = [
        ("lnSpc", origin.line, new.line),
        ("spcBef", origin.before, new.before),
        ("spcAft", origin.after, new.after),
    ];
    for (name, before, after) in spacings {
        if before != after {
            let xml = after.map(|spacing| spacing_xml(p, name, spacing));
            elements.push((vec![name], xml.unwrap_or_default()));
        }
    }
    elements.extend(marker_changes(p, &origin.marker, &new.marker));
    if origin.bullet != new.bullet {
        let names = vec!["buNone", "buAutoNum", "buChar", "buBlip"];
        let xml = new.bullet.as_ref().map(|bullet| bullet_xml(p, bullet));
        elements.push((names, xml.unwrap_or_default()));
    }
    if origin.tabs.stops != new.tabs.stops {
        elements.push((vec!["tabLst"], stops_xml(p, &new.tabs)));
    }
    (attributes, elements)
}

/// Позиции табуляции. Без своих позиций — пустая строка.
fn stops_xml(p: &str, tabs: &Tabs) -> String {
    let Some(stops) = &tabs.stops else {
        return String::new();
    };
    let stops: String = stops
        .iter()
        .map(|stop| {
            let kind = match stop.kind {
                TabKind::Start => "l",
                TabKind::Center => "ctr",
                TabKind::End => "r",
                TabKind::Decimal => "dec",
            };
            format!("<{p}tab pos=\"{}\" algn=\"{kind}\"/>", stop.at)
        })
        .collect();
    format!("<{p}tabLst>{stops}</{p}tabLst>")
}

/// Изменившиеся свойства маркера в порядке схемы.
fn marker_changes(p: &str, origin: &Marker, new: &Marker) -> Elements {
    let mut elements = Vec::new();
    if origin.color != new.color {
        let xml = new.color.as_ref().map(|color| match color {
            Some(color) => format!("<{p}buClr>{}</{p}buClr>", color_xml(color, p)),
            None => format!("<{p}buClrTx/>"),
        });
        elements.push((vec!["buClrTx", "buClr"], xml.unwrap_or_default()));
    }
    if origin.size != new.size {
        let xml = new.size.map(|size| match size {
            Some(MarkerSize::Percent(value)) => format!("<{p}buSzPct val=\"{value}\"/>"),
            Some(MarkerSize::Exact(value)) => format!("<{p}buSzPts val=\"{value}\"/>"),
            None => format!("<{p}buSzTx/>"),
        });
        let names = vec!["buSzTx", "buSzPct", "buSzPts"];
        elements.push((names, xml.unwrap_or_default()));
    }
    if origin.font != new.font {
        let xml = new.font.as_ref().map(|font| match font {
            Some(font) => format!("<{p}buFont typeface=\"{}\"/>", escape_attribute(font)),
            None => format!("<{p}buFontTx/>"),
        });
        elements.push((vec!["buFontTx", "buFont"], xml.unwrap_or_default()));
    }
    elements
}

fn change_paragraph(
    tree: &XmlTree,
    node: NodeId,
    p: &str,
    origin: &TextParagraph,
    new: &TextParagraph,
    patch: &mut Patch,
) {
    let (attributes, elements) = differences(p, origin, new);
    for (name, value) in attributes {
        patch.set_attribute(tree, node, name, value.as_deref());
    }
    let mut children = Children::new(tree, node, PARAGRAPH);
    for (names, xml) in elements {
        children.set(&names, xml);
    }
    children.write(patch);
}

/// Свойства абзаца, у которого их не было. Пустая строка — они не нужны.
fn paragraph_xml(p: &str, origin: &TextParagraph, new: &TextParagraph) -> String {
    let (attributes, elements) = differences(p, origin, new);
    let attributes: String = attributes
        .into_iter()
        .filter_map(|(name, value)| Some(format!(" {name}=\"{}\"", value?)))
        .collect();
    let elements: String = elements.into_iter().map(|(_, xml)| xml).collect();
    match (attributes.is_empty(), elements.is_empty()) {
        (true, true) => String::new(),
        (false, true) => format!("<{p}pPr{attributes}/>"),
        _ => format!("<{p}pPr{attributes}>{elements}</{p}pPr>"),
    }
}

pub(super) fn spacing_xml(p: &str, name: &str, spacing: Spacing) -> String {
    match spacing {
        Spacing::Percent(value) => {
            format!("<{p}{name}><{p}spcPct val=\"{value}\"/></{p}{name}>")
        }
        Spacing::Exact(value) => format!("<{p}{name}><{p}spcPts val=\"{value}\"/></{p}{name}>"),
    }
}

pub(super) fn bullet_xml(p: &str, bullet: &Option<Bullet>) -> String {
    match bullet {
        None => format!("<{p}buNone/>"),
        Some(Bullet::Text(text)) => {
            format!("<{p}buChar char=\"{}\"/>", escape_attribute(text))
        }
        Some(Bullet::Number(own)) => {
            let digits = match own.digits {
                Digits::Arabic => "arabic",
                Digits::SmallLetters => "alphaLc",
                Digits::Letters => "alphaUc",
                Digits::SmallRoman => "romanLc",
                Digits::Roman => "romanUc",
            };
            let signs = match own.sample.as_str() {
                "(%)" => "ParenBoth",
                "%)" => "ParenR",
                // Без знаков бывают только числа.
                "%" if own.digits == Digits::Arabic => "Plain",
                _ => "Period",
            };
            let start = match own.start {
                1 => String::new(),
                start => format!(" startAt=\"{start}\""),
            };
            format!("<{p}buAutoNum type=\"{digits}{signs}\"{start}/>")
        }
    }
}

/// Идентификаторы полей даты и номера слайда.
const DATE: &str = "{12E7B974-C84E-4C2B-BA4B-8BB3798EBA55}";
const NUMBER: &str = "{B6F15528-21DE-4FAA-801E-634DDDAF4B2B}";

/// Абзацы новой фигуры.
pub(super) fn new_paragraphs(p: &str, text: &[TextParagraph], links: &LinkTable) -> String {
    let empty = TextParagraph::default();
    let plain = TextStyle::default();
    let line = |paragraph: &TextParagraph| {
        let mut runs = String::new();
        for run in &paragraph.runs {
            let properties = properties(None, p, "rPr", &plain, &run.style);
            let properties = links.add(run.link.as_ref(), properties, p, "rPr");
            if let Some(index) = run.date_format.filter(|n| *n <= 12) {
                let text = escape_text(&run.text);
                let kind = index + 1;
                runs.push_str(&format!(r#"<{p}fld id="{DATE}" type="datetime{kind}">{properties}<{p}t>{text}</{p}t></{p}fld>"#));
                continue;
            }
            if run.is_number {
                let text = escape_text(&run.text);
                runs.push_str(&format!(
                    "<{p}fld id=\"{NUMBER}\" type=\"slidenum\">{properties}<{p}t>{text}</{p}t></{p}fld>"
                ));
                continue;
            }
            for (index, line) in run.text.split(LINE_BREAK).enumerate() {
                if index > 0 {
                    runs.push_str(&format!("<{p}br>{properties}</{p}br>"));
                }
                if !line.is_empty() {
                    let text = escape_text(line);
                    runs.push_str(&format!("<{p}r>{properties}<{p}t>{text}</{p}t></{p}r>"));
                }
            }
        }
        let end = match (runs.is_empty(), paragraph.runs.first()) {
            (true, Some(run)) => properties(None, p, "endParaRPr", &plain, &run.style),
            _ => String::new(),
        };
        let own = paragraph_xml(p, &empty, paragraph);
        format!("<{p}p>{own}{runs}{end}</{p}p>")
    };
    match text.is_empty() {
        true => format!("<{p}p/>"),
        false => text.iter().map(line).collect(),
    }
}

/// Порядок внутри `lstStyle`.
const LEVELS: [&str; 11] = [
    "defPPr", "lvl1pPr", "lvl2pPr", "lvl3pPr", "lvl4pPr", "lvl5pPr", "lvl6pPr", "lvl7pPr",
    "lvl8pPr", "lvl9pPr", "extLst",
];

/// Меняет уровни `lstStyle`. Свойства, которых модель не знает, остаются.
pub(super) fn change_levels(
    tree: &XmlTree,
    list: NodeId,
    p: &str,
    (old, new): (&[Level], &[Level]),
    patch: &mut Patch,
) {
    let empty = Level::default();
    let mut added = Children::new(tree, list, &LEVELS);
    for (at, name) in LEVELS[1..=9].iter().enumerate() {
        let (from, to) = (old.get(at), new.get(at));
        let (from, to) = (from.unwrap_or(&empty), to.unwrap_or(&empty));
        if from == to {
            continue;
        }
        let Some(node) = tree.child(list, ns::DRAWING, name) else {
            added.set(&[name], level_xml(p, at, to));
            continue;
        };
        if *to == empty {
            added.set(&[name], String::new());
            continue;
        }
        let (attributes, elements) = differences(p, &line_of(from), &line_of(to));
        for (name, value) in attributes {
            patch.set_attribute(tree, node, name, value.as_deref());
        }
        let mut children = Children::new(tree, node, PARAGRAPH);
        for (names, xml) in elements {
            children.set(&names, xml);
        }
        if from.style != to.style {
            let known = tree.child(node, ns::DRAWING, "defRPr");
            let known = known.map(|node| (tree, node));
            let xml = properties(known, p, "defRPr", &from.style, &to.style);
            children.set(&["defRPr"], xml);
        }
        children.write(patch);
    }
    added.write(patch);
}

/// Абзац с теми же свойствами, что у уровня.
fn line_of(level: &Level) -> TextParagraph {
    TextParagraph {
        align: level.align,
        bullet: level.bullet.clone(),
        marker: level.marker.clone(),
        line: level.line,
        before: level.before,
        after: level.after,
        margin: level.margin,
        indent: level.indent,
        tabs: level.tabs.clone(),
        ..TextParagraph::default()
    }
}

fn level_xml(p: &str, at: usize, level: &Level) -> String {
    if *level == Level::default() {
        return String::new();
    }
    let plain = TextStyle::default();
    let mut attributes = String::new();
    let mut add = |name: &str, value: Option<String>| {
        if let Some(value) = value {
            attributes.push_str(&format!(" {name}=\"{value}\""));
        }
    };
    add("marL", level.margin.map(|value| value.to_string()));
    add("indent", level.indent.map(|value| value.to_string()));
    add("defTabSz", level.tabs.step.map(|value| value.to_string()));
    add(
        "algn",
        level.align.map(|align| align_name(align).to_owned()),
    );
    let spacing = |name, value: Option<Spacing>| {
        value.map_or(String::new(), |value| spacing_xml(p, name, value))
    };
    let bullet = level.bullet.as_ref();
    let bullet = bullet.map_or(String::new(), |bullet| bullet_xml(p, bullet));
    let marker = marker_changes(p, &Marker::default(), &level.marker);
    let marker: String = marker.into_iter().map(|(_, xml)| xml).collect();
    let at = at + 1;
    format!(
        "<{p}lvl{at}pPr{attributes}>{}{}{}{marker}{bullet}{}{}</{p}lvl{at}pPr>",
        spacing("lnSpc", level.line),
        spacing("spcBef", level.before),
        spacing("spcAft", level.after),
        stops_xml(p, &level.tabs),
        properties(None, p, "defRPr", &plain, &level.style)
    )
}

/// Уровни `lstStyle`, если они заданы у самой фигуры.
pub(super) fn levels_xml(p: &str, levels: &[Level]) -> String {
    let levels = levels.iter().enumerate();
    let levels: String = levels.map(|(at, level)| level_xml(p, at, level)).collect();
    match levels.is_empty() {
        true => format!("<{p}lstStyle/>"),
        false => format!("<{p}lstStyle>{levels}</{p}lstStyle>"),
    }
}

fn is_plain(text: &str) -> bool {
    !text.is_empty() && !text.contains(LINE_BREAK)
}

fn align_name(align: Align) -> &'static str {
    match align {
        Align::Start => "l",
        Align::Center => "ctr",
        Align::End => "r",
        Align::Justify => "just",
    }
}
