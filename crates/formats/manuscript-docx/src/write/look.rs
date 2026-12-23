//! Свойства символов и абзацев. Порядок элементов задан схемой Word.

use ro_codecs::xml::escape_attribute;
use ro_manuscript::{
    Align, Edge, Leading, Line, ParagraphLook, Revision, RevisionKind, Script, Stroke, TabAlign,
    TextLook, Underline,
};

/// Больше 22 дюймов Word не принимает.
const LONGEST: i32 = 31_680;

pub(super) fn length(value: i32) -> i32 {
    value.clamp(-LONGEST, LONGEST)
}

pub(super) fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("{red:02X}{green:02X}{blue:02X}")
}

fn flag(output: &mut String, name: &str, value: Option<bool>) {
    match value {
        Some(true) => *output += &format!("<w:{name}/>"),
        Some(false) => *output += &format!("<w:{name} w:val=\"0\"/>"),
        None => {}
    }
}

fn value(output: &mut String, name: &str, value: Option<impl std::fmt::Display>) {
    if let Some(value) = value {
        *output += &format!("<w:{name} w:val=\"{value}\"/>");
    }
}

/// Дата, если она записана по ISO 8601.
pub(super) fn date(text: &str) -> String {
    let is_known = text.len() >= 10
        && text.is_ascii()
        && text.starts_with(|first: char| first.is_ascii_digit())
        && text
            .chars()
            .all(|c| c.is_ascii_digit() || "-:.TZ+".contains(c));
    match is_known {
        true => format!(" w:date=\"{text}\""),
        false => String::new(),
    }
}

/// Содержимое `rPr`.
pub(super) fn text(look: &TextLook) -> String {
    let mut output = String::new();
    value(
        &mut output,
        "rStyle",
        look.style.as_deref().map(escape_attribute),
    );
    if let Some(font) = &look.font {
        let font = escape_attribute(font);
        output += &format!(
            "<w:rFonts w:ascii=\"{font}\" w:hAnsi=\"{font}\" w:eastAsia=\"{font}\" w:cs=\"{font}\"/>"
        );
    }
    flag(&mut output, "b", look.bold);
    flag(&mut output, "bCs", look.bold);
    flag(&mut output, "i", look.italic);
    flag(&mut output, "iCs", look.italic);
    flag(&mut output, "caps", look.caps);
    flag(&mut output, "smallCaps", look.small_caps);
    flag(&mut output, "strike", look.strike);
    flag(&mut output, "dstrike", look.double_strike);
    flag(&mut output, "vanish", look.hidden);
    value(&mut output, "color", look.color.map(hex));
    value(&mut output, "spacing", look.spacing.map(length));
    value(&mut output, "position", look.raise.map(length));
    let size = look.half_points.map(|size| size.clamp(2, 3276));
    value(&mut output, "sz", size);
    value(&mut output, "szCs", size);
    value(&mut output, "u", look.underline.map(underline));
    if let Some(fill) = look.background {
        output += &shade(fill);
    }
    let script = look.script.map(|script| match script {
        Script::Normal => "baseline",
        Script::Above => "superscript",
        Script::Below => "subscript",
    });
    value(&mut output, "vertAlign", script);
    value(
        &mut output,
        "lang",
        look.language.as_deref().map(escape_attribute),
    );
    output
}

pub(super) fn properties(look: &TextLook) -> String {
    let inner = text(look);
    match inner.is_empty() {
        true => inner,
        false => format!("<w:rPr>{inner}</w:rPr>"),
    }
}

fn underline(line: Underline) -> &'static str {
    match line {
        Underline::None => "none",
        Underline::Single => "single",
        Underline::Words => "words",
        Underline::Double => "double",
        Underline::Thick => "thick",
        Underline::Dotted => "dotted",
        Underline::Dashed => "dash",
        Underline::Wave => "wave",
    }
}

pub(super) fn shade(fill: [u8; 3]) -> String {
    format!(
        "<w:shd w:val=\"clear\" w:color=\"auto\" w:fill=\"{}\"/>",
        hex(fill)
    )
}

/// Линии по порядку схемы: сверху, слева, снизу, справа.
pub(super) fn edges(edges: &[Option<Edge>; 4]) -> String {
    let mut output = String::new();
    for (name, side) in [("top", 0), ("left", 3), ("bottom", 2), ("right", 1)] {
        let Some(edge) = edges[side] else {
            continue;
        };
        let stroke = match edge.stroke {
            _ if edge.width == 0 => "nil",
            Stroke::Single => "single",
            Stroke::Thick => "thick",
            Stroke::Double => "double",
            Stroke::Dotted => "dotted",
            Stroke::Dashed => "dashed",
        };
        let color = edge.color.map_or_else(|| "auto".to_owned(), hex);
        output += &format!(
            "<w:{name} w:val=\"{stroke}\" w:sz=\"{}\" w:space=\"{}\" w:color=\"{color}\"/>",
            edge.width.min(96),
            edge.space.min(31)
        );
    }
    output
}

pub(super) fn align(align: Align) -> &'static str {
    match align {
        Align::Start => "left",
        Align::Center => "center",
        Align::End => "right",
        Align::Justify => "both",
    }
}

/// Содержимое `pPr` до `rPr`.
pub(super) fn paragraph(style: Option<&str>, look: &ParagraphLook) -> String {
    let mut output = String::new();
    value(&mut output, "pStyle", style.map(escape_attribute));
    flag(&mut output, "keepNext", look.keep_next);
    flag(&mut output, "keepLines", look.keep_lines);
    flag(&mut output, "pageBreakBefore", look.page_break);
    flag(&mut output, "widowControl", look.widow_control);
    if let Some((list, level)) = look.list {
        output += &format!(
            "<w:numPr><w:ilvl w:val=\"{}\"/><w:numId w:val=\"{}\"/></w:numPr>",
            level.min(8),
            // Нулевой номер в Word отменяет список стиля.
            list.wrapping_add(1)
        );
    }
    let lines = edges(&look.edges);
    if !lines.is_empty() {
        output += &format!("<w:pBdr>{lines}</w:pBdr>");
    }
    if let Some(fill) = look.fill {
        output += &shade(fill);
    }
    if !look.tabs.is_empty() {
        output += "<w:tabs>";
        for tab in &look.tabs {
            let align = match tab.align {
                TabAlign::Start => "left",
                TabAlign::Center => "center",
                TabAlign::End => "right",
                TabAlign::Decimal => "decimal",
            };
            let leader = match tab.leader {
                Line::None => "none",
                Line::Dots => "dot",
                Line::Dashes => "hyphen",
                Line::Solid => "underscore",
            };
            let place = length(tab.place);
            output +=
                &format!("<w:tab w:val=\"{align}\" w:leader=\"{leader}\" w:pos=\"{place}\"/>");
        }
        output += "</w:tabs>";
    }
    spacing(&mut output, look);
    let mut indents = String::new();
    for (name, value) in [("left", look.start), ("right", look.end)] {
        if let Some(value) = value {
            indents += &format!(" w:{name}=\"{}\"", length(value));
        }
    }
    match look.first.map(length) {
        Some(value) if value < 0 => indents += &format!(" w:hanging=\"{}\"", -value),
        Some(value) => indents += &format!(" w:firstLine=\"{value}\""),
        None => {}
    }
    if !indents.is_empty() {
        output += &format!("<w:ind{indents}/>");
    }
    flag(&mut output, "contextualSpacing", look.contextual);
    value(&mut output, "jc", look.align.map(align));
    value(
        &mut output,
        "outlineLvl",
        look.outline.map(|level| level.min(9)),
    );
    output
}

fn spacing(output: &mut String, look: &ParagraphLook) {
    let mut inner = String::new();
    for (name, value) in [("before", look.before), ("after", look.after)] {
        if let Some(value) = value {
            inner += &format!(" w:{name}=\"{}\"", length(value).max(0));
        }
    }
    if let Some(leading) = look.leading {
        let (value, rule) = match leading {
            Leading::Lines(value) => (value, "auto"),
            Leading::AtLeast(value) => (value, "atLeast"),
            Leading::Exactly(value) => (value, "exact"),
        };
        inner += &format!(" w:line=\"{}\" w:lineRule=\"{rule}\"", length(value).max(1));
    }
    if !inner.is_empty() {
        *output += &format!("<w:spacing{inner}/>");
    }
}

/// Начало и конец исправления.
pub(super) fn revision(revision: &Revision, id: u32) -> (String, &'static str) {
    let (name, end) = match revision.kind {
        RevisionKind::Inserted => ("ins", "</w:ins>"),
        RevisionKind::Deleted => ("del", "</w:del>"),
    };
    let start = format!(
        "<w:{name} w:id=\"{id}\" w:author=\"{}\"{}>",
        escape_attribute(&revision.author),
        date(&revision.date)
    );
    (start, end)
}
