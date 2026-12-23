//! Стили ячеек.

use ro_codecs::xml::escape_attribute;
use ro_ledger::{Align, Edge, Font, Look, Script, Underline, VerticalAlign};
use ro_odf::attribute;
use ro_odf::units::hex;
use ro_sheets::BorderLine;

use super::Writer;
use crate::{INDENT, number};

/// Свойства текста.
pub(super) fn font(font: &Font) -> String {
    let mut output = format!(
        "{} fo:font-size=\"{}pt\" fo:font-weight=\"{}\" fo:font-style=\"{}\"",
        attribute("style:font-name", &font.name),
        font.size,
        if font.bold { "bold" } else { "normal" },
        if font.italic { "italic" } else { "normal" }
    );
    output += match font.underline {
        Underline::None => " style:text-underline-style=\"none\"",
        Underline::Single => {
            " style:text-underline-style=\"solid\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\""
        }
        Underline::Double => {
            " style:text-underline-style=\"solid\" style:text-underline-type=\"double\" style:text-underline-width=\"auto\" style:text-underline-color=\"font-color\""
        }
    };
    output += match font.strike {
        true => " style:text-line-through-style=\"solid\"",
        false => " style:text-line-through-style=\"none\"",
    };
    output += match font.script {
        Script::Normal => "",
        Script::Above => " style:text-position=\"super 58%\"",
        Script::Below => " style:text-position=\"sub 58%\"",
    };
    output += &match font.color {
        Some(color) => attribute("fo:color", &hex(color)),
        None => " style:use-window-font-color=\"true\"".to_owned(),
    };
    output
}

/// Линия границы. Толщины подобраны так, чтобы линия прочиталась той же.
pub(super) fn edge(edge: &Edge) -> String {
    let (width, stroke) = match edge.line {
        BorderLine::Hair => ("0.25pt", "solid"),
        BorderLine::Dotted => ("0.75pt", "dotted"),
        BorderLine::Dashed => ("0.75pt", "dashed"),
        BorderLine::DashDot => ("0.75pt", "dash-dot"),
        BorderLine::DashDotDot => ("0.75pt", "dash-dot-dot"),
        BorderLine::Thin => ("0.75pt", "solid"),
        BorderLine::MediumDashed => ("1.75pt", "dashed"),
        BorderLine::MediumDashDot | BorderLine::SlantDashDot => ("1.75pt", "dash-dot"),
        BorderLine::MediumDashDotDot => ("1.75pt", "dash-dot-dot"),
        BorderLine::Medium => ("1.75pt", "solid"),
        BorderLine::Thick => ("2.5pt", "solid"),
        BorderLine::Double => ("2.5pt", "double"),
    };
    format!("{width} {stroke} {}", hex(edge.color.unwrap_or_default()))
}

pub(super) fn sides(sides: &[Option<Edge>; 4]) -> String {
    if sides.iter().all(|side| *side == sides[0]) {
        let whole = sides[0].as_ref().map_or_else(|| "none".to_owned(), edge);
        return format!(" fo:border=\"{whole}\"");
    }
    let names = ["left", "right", "top", "bottom"];
    let parts = names.iter().zip(sides).map(|(name, side)| {
        let line = side.as_ref().map_or_else(|| "none".to_owned(), edge);
        format!(" fo:border-{name}=\"{line}\"")
    });
    parts.collect()
}

/// Свойства стиля ячейки: ячейка, абзац и текст.
fn body(look: &Look) -> String {
    let mut cell = sides(&look.edges.sides);
    cell += &match look.fill {
        Some(color) => attribute("fo:background-color", &hex(color)),
        None => " fo:background-color=\"transparent\"".to_owned(),
    };
    if let Some(line) = &look.edges.diagonal {
        for (name, is_on) in [("tl-br", look.edges.falls), ("bl-tr", look.edges.rises)] {
            if is_on {
                cell += &format!(" style:diagonal-{name}=\"{}\"", edge(line));
            }
        }
    }
    cell += match look.vertical {
        VerticalAlign::Top => " style:vertical-align=\"top\"",
        VerticalAlign::Center => " style:vertical-align=\"middle\"",
        VerticalAlign::Bottom => " style:vertical-align=\"bottom\"",
        VerticalAlign::Justify | VerticalAlign::Distributed => " style:vertical-align=\"justify\"",
    };
    cell += match look.wrap {
        true => " fo:wrap-option=\"wrap\"",
        false => " fo:wrap-option=\"no-wrap\"",
    };
    if look.shrinks {
        cell += " style:shrink-to-fit=\"true\"";
    }
    match look.rotation {
        0 => {}
        Look::STACKED => cell += " style:direction=\"ttb\"",
        turn => {
            let angle = i32::from(turn).rem_euclid(360);
            cell += &format!(" style:rotation-angle=\"{angle}\"");
        }
    }
    cell += match (look.is_locked, look.hides_formula) {
        (true, false) => " style:cell-protect=\"protected\"",
        (true, true) => " style:cell-protect=\"protected formula-hidden\"",
        (false, true) => " style:cell-protect=\"formula-hidden\"",
        (false, false) => " style:cell-protect=\"none\"",
    };
    let align = match look.horizontal {
        Align::General => None,
        Align::Left => Some("start"),
        // По центру нескольких ячеек OpenDocument не умеет.
        Align::Center | Align::Across => Some("center"),
        Align::Right => Some("end"),
        Align::Justify | Align::Distributed => Some("justify"),
        Align::Fill => {
            cell += " style:repeat-content=\"true\"";
            None
        }
    };
    cell += match align {
        Some(_) => " style:text-align-source=\"fix\"",
        None => " style:text-align-source=\"value-type\"",
    };
    let mut paragraph = String::new();
    if let Some(align) = align {
        paragraph += &format!(" fo:text-align=\"{align}\"");
    }
    paragraph += &format!(" fo:margin-left=\"{}pt\"", f64::from(look.indent) * INDENT);
    format!(
        "<style:table-cell-properties{cell}/><style:paragraph-properties{paragraph}/><style:text-properties{}/>",
        font(&look.font)
    )
}

impl Writer<'_> {
    pub(super) fn font_name(&mut self, name: &str) {
        if !self.fonts.iter().any(|own| own == name) {
            self.fonts.push(name.to_owned());
        }
    }

    /// Стили всех оформлений. Имя — `ce` с номером оформления.
    pub(super) fn looks(&mut self) {
        let ledger = self.ledger;
        for (index, look) in ledger.looks.iter().enumerate() {
            self.font_name(&look.font.name);
            let body = body(look);
            if index == 0 {
                self.common += &format!(
                    "<style:default-style style:family=\"table-cell\"><style:text-properties{}/></style:default-style>\
                     <style:style style:name=\"Default\" style:family=\"table-cell\">{body}</style:style>",
                    font(&look.font)
                );
            }
            let format = format!("N{index}");
            let mut data = String::new();
            if let Some(styles) = number::styles(&format, &look.number) {
                self.automatic += &styles;
                data = format!(" style:data-style-name=\"{format}\"");
            }
            self.automatic += &format!(
                "<style:style style:name=\"ce{index}\" style:family=\"table-cell\" style:parent-style-name=\"Default\"{data}>{body}</style:style>"
            );
        }
    }

    /// Стиль куска текста.
    pub(super) fn run(&mut self, own: &Font) -> String {
        self.font_name(&own.name);
        let body = format!("><style:text-properties{}/>", font(own));
        self.style("T", "text", &body)
    }
}

/// Значение атрибута без лишних нулей.
pub(super) fn size(points: f64) -> String {
    let text = format!("{points:.2}");
    let text = text.trim_end_matches('0').trim_end_matches('.');
    escape_attribute(&format!("{text}pt"))
}
