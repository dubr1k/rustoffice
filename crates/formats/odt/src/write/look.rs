//! Свойства символов и абзацев.

use ro_manuscript::{
    Align, Edge, Leading, Line, ParagraphLook, Script, Stroke, TabAlign, TextLook, Underline,
};
use ro_odf::attribute;
use ro_odf::units::{hex, length};

use super::Writer;

impl Writer<'_> {
    /// Элемент со свойствами символов или пустая строка.
    pub(super) fn text_properties(&mut self, look: &TextLook) -> String {
        let mut output = String::new();
        let mut add = |name: &str, value: &str| output += &attribute(name, value);
        let on = |value: bool, yes: &'static str, no: &'static str| if value { yes } else { no };
        if let Some(font) = &look.font {
            // Кавычки разорвали бы объявление шрифта.
            let font = font.replace(['\'', '"', ','], "");
            for name in [
                "style:font-name",
                "style:font-name-asian",
                "style:font-name-complex",
            ] {
                add(name, &font);
            }
            if !self.fonts.contains(&font) {
                self.fonts.push(font);
            }
        }
        if let Some(size) = look.half_points {
            let size = length(i32::from(size) * 10);
            add("fo:font-size", &size);
            add("style:font-size-asian", &size);
            add("style:font-size-complex", &size);
        }
        if let Some(bold) = look.bold {
            add("fo:font-weight", on(bold, "bold", "normal"));
        }
        if let Some(italic) = look.italic {
            add("fo:font-style", on(italic, "italic", "normal"));
        }
        if let Some(kind) = look.underline {
            let (style, more) = match kind {
                Underline::None => ("none", None),
                Underline::Single => ("solid", None),
                Underline::Words => (
                    "solid",
                    Some(("style:text-underline-mode", "skip-white-space")),
                ),
                Underline::Double => ("solid", Some(("style:text-underline-type", "double"))),
                Underline::Thick => ("solid", Some(("style:text-underline-width", "bold"))),
                Underline::Dotted => ("dotted", None),
                Underline::Dashed => ("dash", None),
                Underline::Wave => ("wave", None),
            };
            add("style:text-underline-style", style);
            if kind != Underline::None {
                if !matches!(kind, Underline::Thick) {
                    add("style:text-underline-width", "auto");
                }
                add("style:text-underline-color", "font-color");
            }
            if let Some((name, value)) = more {
                add(name, value);
            }
        }
        if look.strike.is_some() || look.double_strike.is_some() {
            let is_double = look.double_strike == Some(true);
            let is_struck = is_double || look.strike == Some(true);
            add(
                "style:text-line-through-style",
                on(is_struck, "solid", "none"),
            );
            if is_struck {
                add(
                    "style:text-line-through-type",
                    on(is_double, "double", "single"),
                );
            }
        }
        if let Some(caps) = look.caps {
            add("fo:text-transform", on(caps, "uppercase", "none"));
        }
        if let Some(small) = look.small_caps {
            add("fo:font-variant", on(small, "small-caps", "normal"));
        }
        if let Some(hidden) = look.hidden {
            add("text:display", on(hidden, "none", "true"));
        }
        match (look.script, look.raise) {
            (Some(Script::Above), _) => add("style:text-position", "super 58%"),
            (Some(Script::Below), _) => add("style:text-position", "sub 58%"),
            (_, Some(raise)) => {
                let size = f64::from(look.half_points.unwrap_or(24));
                let share = (f64::from(raise) / size * 100.0)
                    .round()
                    .clamp(-100.0, 100.0);
                add("style:text-position", &format!("{share}% 100%"));
            }
            (Some(Script::Normal), None) => add("style:text-position", "0% 100%"),
            (None, None) => {}
        }
        if let Some(color) = look.color {
            add("fo:color", &hex(color));
        }
        if let Some(color) = look.background {
            add("fo:background-color", &hex(color));
        }
        if let Some(spacing) = look.spacing {
            add("fo:letter-spacing", &length(spacing));
        }
        if let Some(language) = &look.language {
            let (language, country) = language.split_once('-').unwrap_or((language, "none"));
            add("fo:language", language);
            add("fo:country", country);
        }
        match output.is_empty() {
            true => output,
            false => format!("<style:text-properties{output}/>"),
        }
    }
}

/// Элемент со свойствами абзаца. `more` — дополнительные атрибуты.
pub(super) fn paragraph(look: &ParagraphLook, more: &str) -> String {
    let mut output = more.to_owned();
    let mut add = |name: &str, value: &str| output += &attribute(name, value);
    if let Some(align) = look.align {
        add(
            "fo:text-align",
            match align {
                Align::Start => "start",
                Align::Center => "center",
                Align::End => "end",
                Align::Justify => "justify",
            },
        );
    }
    for (name, value) in [
        ("fo:margin-top", look.before),
        ("fo:margin-bottom", look.after),
        ("fo:margin-left", look.start),
        ("fo:margin-right", look.end),
        ("fo:text-indent", look.first),
    ] {
        if let Some(value) = value {
            add(name, &length(value));
        }
    }
    match look.leading {
        Some(Leading::Lines(lines)) => {
            // Единица в модели равна 1/240 строки. Двух десятичных
            // знаков процента достаточно для точного возврата к ней.
            let share = format!("{:.2}", f64::from(lines.max(1)) / 2.4);
            let share = share.trim_end_matches('0').trim_end_matches('.');
            add("fo:line-height", &format!("{share}%"));
        }
        Some(Leading::AtLeast(size)) => add("style:line-height-at-least", &length(size)),
        Some(Leading::Exactly(size)) => add("fo:line-height", &length(size)),
        None => {}
    }
    if let Some(is_on) = look.page_break {
        add("fo:break-before", if is_on { "page" } else { "auto" });
    }
    for (name, value) in [
        ("fo:keep-with-next", look.keep_next),
        ("fo:keep-together", look.keep_lines),
    ] {
        if let Some(is_on) = value {
            add(name, if is_on { "always" } else { "auto" });
        }
    }
    if let Some(is_on) = look.widow_control {
        let lines = if is_on { "2" } else { "0" };
        add("fo:widows", lines);
        add("fo:orphans", lines);
    }
    if let Some(is_on) = look.contextual {
        add(
            "style:contextual-spacing",
            if is_on { "true" } else { "false" },
        );
    }
    if let Some(fill) = look.fill {
        add("fo:background-color", &hex(fill));
    }
    output += &edges(&look.edges, true);
    let start = look.start.unwrap_or_default();
    let mut tabs = String::new();
    for tab in &look.tabs {
        // Позиция отсчитывается от отступа абзаца.
        tabs += "<style:tab-stop";
        tabs += &attribute("style:position", &length(tab.place - start));
        tabs += match tab.align {
            TabAlign::Start => "",
            TabAlign::Center => " style:type=\"center\"",
            TabAlign::End => " style:type=\"right\"",
            TabAlign::Decimal => " style:type=\"char\" style:char=\",\"",
        };
        tabs += match tab.leader {
            Line::None => "",
            Line::Dots => " style:leader-style=\"dotted\" style:leader-text=\".\"",
            Line::Dashes => " style:leader-style=\"dash\" style:leader-text=\"-\"",
            Line::Solid => " style:leader-style=\"solid\" style:leader-text=\"_\"",
        };
        tabs += "/>";
    }
    if output.is_empty() && tabs.is_empty() {
        return output;
    }
    if !tabs.is_empty() {
        tabs = format!("<style:tab-stops>{tabs}</style:tab-stops>");
    }
    format!("<style:paragraph-properties{output}>{tabs}</style:paragraph-properties>")
}

pub(super) fn edges(edges: &[Option<Edge>; 4], has_space: bool) -> String {
    let mut output = String::new();
    for (edge, side) in edges.iter().zip(["top", "right", "bottom", "left"]) {
        let Some(edge) = edge.filter(|edge| edge.width > 0) else {
            continue;
        };
        let stroke = match edge.stroke {
            Stroke::Single | Stroke::Thick => "solid",
            Stroke::Double => "double",
            Stroke::Dotted => "dotted",
            Stroke::Dashed => "dashed",
        };
        let width = f64::from(edge.width) / 8.0;
        let color = hex(edge.color.unwrap_or_default());
        output += &format!(" fo:border-{side}=\"{width}pt {stroke} {color}\"");
        if has_space {
            output += &format!(" fo:padding-{side}=\"{}pt\"", edge.space);
        }
    }
    output
}
