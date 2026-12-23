//! Оформление документа свойствами CSS.

use std::fmt::Write as _;

use ro_manuscript::{Align, Edge, Leading, ParagraphLook, Script, Stroke, TextLook, Underline};

fn points(twips: i32) -> String {
    let text = format!("{:.2}", f64::from(twips) / 20.0);
    let text = text.trim_end_matches('0').trim_end_matches('.');
    format!("{text}pt")
}

pub(super) fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("#{red:02x}{green:02x}{blue:02x}")
}

/// Имя шрифта без знаков, которые закрыли бы кавычки.
fn family(font: &str) -> String {
    let is_safe = |symbol: &char| symbol.is_alphanumeric() || " -_.".contains(*symbol);
    format!("'{}'", font.chars().filter(is_safe).collect::<String>())
}

/// Свойства символов, которые отличаются от основы.
pub(super) fn text(look: &TextLook, base: &TextLook) -> String {
    let mut css = String::new();
    let mut add = |name: &str, value: &str| {
        // Запись в строку не бывает неудачной.
        let _ = write!(css, "{name}:{value};");
    };
    if let Some(font) = look.font.as_deref().filter(|_| look.font != base.font) {
        add("font-family", &family(font));
    }
    if let Some(size) = look
        .half_points
        .filter(|_| look.half_points != base.half_points)
    {
        add("font-size", &points(i32::from(size) * 10));
    }
    let is_on = |value: Option<bool>| value.unwrap_or_default();
    if is_on(look.bold) != is_on(base.bold) {
        add(
            "font-weight",
            if is_on(look.bold) { "bold" } else { "normal" },
        );
    }
    if is_on(look.italic) != is_on(base.italic) {
        add(
            "font-style",
            if is_on(look.italic) {
                "italic"
            } else {
                "normal"
            },
        );
    }
    let line = look.underline.filter(|line| *line != Underline::None);
    let is_struck = is_on(look.strike) || is_on(look.double_strike);
    if line.is_some() || is_struck {
        let mut value = Vec::new();
        value.extend(line.map(|_| "underline"));
        value.extend(is_struck.then_some("line-through"));
        add("text-decoration-line", &value.join(" "));
        match line {
            Some(Underline::Double) => add("text-decoration-style", "double"),
            Some(Underline::Dotted) => add("text-decoration-style", "dotted"),
            Some(Underline::Dashed) => add("text-decoration-style", "dashed"),
            Some(Underline::Wave) => add("text-decoration-style", "wavy"),
            _ if is_on(look.double_strike) => add("text-decoration-style", "double"),
            _ => {}
        }
    }
    match look.script {
        Some(Script::Above) => add("vertical-align", "super"),
        Some(Script::Below) => add("vertical-align", "sub"),
        _ => {
            if let Some(raise) = look.raise.filter(|raise| *raise != 0) {
                add("position", "relative");
                add("bottom", &points(raise.saturating_mul(10)));
            }
        }
    }
    if let Some(color) = look.color.filter(|_| look.color != base.color) {
        add("color", &hex(color));
    }
    if let Some(color) = look
        .background
        .filter(|_| look.background != base.background)
    {
        add("background-color", &hex(color));
    }
    if is_on(look.caps) {
        add("text-transform", "uppercase");
    }
    if is_on(look.small_caps) {
        add("font-variant", "small-caps");
    }
    if let Some(spacing) = look.spacing.filter(|spacing| *spacing != 0) {
        add("letter-spacing", &points(spacing));
    }
    css
}

/// Свойства абзаца.
pub(super) fn paragraph(look: &ParagraphLook) -> String {
    let mut css = String::new();
    let mut add = |name: &str, value: &str| {
        let _ = write!(css, "{name}:{value};");
    };
    add(
        "margin-top",
        &points(look.before.unwrap_or_default().max(0)),
    );
    add(
        "margin-bottom",
        &points(look.after.unwrap_or_default().max(0)),
    );
    for (name, value) in [
        ("margin-left", look.start),
        ("margin-right", look.end),
        ("text-indent", look.first),
    ] {
        if let Some(value) = value.filter(|value| *value != 0) {
            add(name, &points(value));
        }
    }
    let align = look.align.map(|align| match align {
        Align::Start => "left",
        Align::Center => "center",
        Align::End => "right",
        Align::Justify => "justify",
    });
    if let Some(align) = align {
        add("text-align", align);
    }
    match look.leading {
        // Одинарный интервал Word соответствует примерно 1,2 кегля.
        Some(Leading::Lines(value)) => {
            add("line-height", &format!("{:.2}", f64::from(value) / 200.0));
        }
        Some(Leading::Exactly(value)) => add("line-height", &points(value)),
        Some(Leading::AtLeast(_)) | None => {}
    }
    if look.page_break == Some(true) {
        add("break-before", "page");
    }
    if let Some(fill) = look.fill {
        add("background-color", &hex(fill));
    }
    css + &edges(&look.edges, true)
}

pub(super) fn edges(edges: &[Option<Edge>; 4], has_space: bool) -> String {
    let mut css = String::new();
    for (side, name) in ["top", "right", "bottom", "left"].iter().enumerate() {
        let Some(edge) = edges[side].filter(|edge| edge.width > 0) else {
            continue;
        };
        let stroke = match edge.stroke {
            Stroke::Single | Stroke::Thick => "solid",
            Stroke::Double => "double",
            Stroke::Dotted => "dotted",
            Stroke::Dashed => "dashed",
        };
        let color = edge.color.map_or_else(|| "currentcolor".to_owned(), hex);
        let width = f64::from(edge.width) / 8.0;
        let _ = write!(css, "border-{name}:{width:.2}pt {stroke} {color};");
        if has_space && edge.space > 0 {
            let _ = write!(css, "padding-{name}:{}pt;", edge.space);
        }
    }
    css
}
