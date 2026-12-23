//! Таблица стилей.

use ro_codecs::xml::escape_attribute;
use ro_xlsx::{BORDER_LINES, BUILTIN_FORMATS};

use super::MAIN;
use crate::{Align, Edge, Edges, Font, Look, Script, Underline, VerticalAlign};

/// Свои форматы чисел Excel нумерует отсюда.
const FIRST_FORMAT: usize = 164;

pub(super) fn hex([red, green, blue]: [u8; 3]) -> String {
    format!("FF{red:02X}{green:02X}{blue:02X}")
}

/// Разные элементы таблицы и их номера.
#[derive(Default)]
struct Pool(Vec<String>);

impl Pool {
    fn add(&mut self, item: String) -> usize {
        let known = self.0.iter().rposition(|own| *own == item);
        known.unwrap_or_else(|| {
            self.0.push(item);
            self.0.len() - 1
        })
    }

    fn list(&self, name: &str) -> String {
        format!(
            "<{name} count=\"{}\">{}</{name}>",
            self.0.len(),
            self.0.concat()
        )
    }
}

pub(super) fn styles(looks: &[Look]) -> String {
    let (mut fonts, mut fills, mut borders) = (Pool::default(), Pool::default(), Pool::default());
    // Первые две заливки обязательны и заняты Excel.
    fills.add("<fill><patternFill patternType=\"none\"/></fill>".to_owned());
    fills.add("<fill><patternFill patternType=\"gray125\"/></fill>".to_owned());
    borders.add(edges(&Edges::default()));
    let mut codes: Vec<&str> = Vec::new();
    let mut records = String::new();
    for look in looks {
        let known = BUILTIN_FORMATS.iter();
        let known = known.clone().find(|(_, code)| *code == look.number);
        let number = known.map_or_else(
            || {
                let place = codes.iter().position(|code| *code == look.number);
                let place = place.unwrap_or_else(|| {
                    codes.push(&look.number);
                    codes.len() - 1
                });
                FIRST_FORMAT + place
            },
            |(number, _)| *number as usize,
        );
        let font = fonts.add(font(&look.font, "font", "name"));
        let fill = look.fill.map_or(0, |color| {
            fills.add(format!(
                "<fill><patternFill patternType=\"solid\"><fgColor rgb=\"{}\"/><bgColor indexed=\"64\"/></patternFill></fill>",
                hex(color)
            ))
        });
        let border = borders.add(edges(&look.edges));
        records += &format!(
            "<xf numFmtId=\"{number}\" fontId=\"{font}\" fillId=\"{fill}\" borderId=\"{border}\" xfId=\"0\"\
             {}{}{}{} applyAlignment=\"1\" applyProtection=\"1\">{}</xf>",
            flag("applyNumberFormat", number != 0),
            flag("applyFont", font != 0),
            flag("applyFill", fill != 0),
            flag("applyBorder", border != 0),
            alignment(look)
        );
    }
    let formats = codes.iter().enumerate().map(|(index, code)| {
        format!(
            "<numFmt numFmtId=\"{}\" formatCode=\"{}\"/>",
            FIRST_FORMAT + index,
            escape_attribute(code)
        )
    });
    let formats = match codes.is_empty() {
        true => String::new(),
        false => format!(
            "<numFmts count=\"{}\">{}</numFmts>",
            codes.len(),
            formats.collect::<String>()
        ),
    };
    format!(
        "<styleSheet {MAIN}>{formats}{}{}{}<cellStyleXfs count=\"1\"><xf numFmtId=\"0\" fontId=\"0\" fillId=\"0\" borderId=\"0\"/></cellStyleXfs>\
         <cellXfs count=\"{}\">{records}</cellXfs><cellStyles count=\"1\"><cellStyle name=\"Normal\" xfId=\"0\" builtinId=\"0\"/></cellStyles></styleSheet>",
        fonts.list("fonts"),
        fills.list("fills"),
        borders.list("borders"),
        looks.len()
    )
}

fn flag(name: &str, is_on: bool) -> String {
    match is_on {
        true => format!(" {name}=\"1\""),
        false => String::new(),
    }
}

/// Шрифт ячейки или куска текста: у них разные имена элементов.
pub(super) fn font(font: &Font, tag: &str, name: &str) -> String {
    let mut output = format!("<{tag}>");
    for (tag, is_on) in [
        ("b", font.bold),
        ("i", font.italic),
        ("strike", font.strike),
    ] {
        if is_on {
            output += &format!("<{tag}/>");
        }
    }
    output += match font.underline {
        Underline::None => "",
        Underline::Single => "<u/>",
        Underline::Double => "<u val=\"double\"/>",
    };
    output += match font.script {
        Script::Normal => "",
        Script::Above => "<vertAlign val=\"superscript\"/>",
        Script::Below => "<vertAlign val=\"subscript\"/>",
    };
    output += &format!("<sz val=\"{}\"/>", font.size.clamp(1.0, 409.0));
    if let Some(color) = font.color {
        output += &format!("<color rgb=\"{}\"/>", hex(color));
    }
    output + &format!("<{name} val=\"{}\"/></{tag}>", escape_attribute(&font.name))
}

fn edges(edges: &Edges) -> String {
    let side = |name: &str, edge: Option<Edge>| {
        let line = edge.and_then(|edge| {
            let mut lines = BORDER_LINES.iter();
            Some((lines.find(|(_, line)| *line == edge.line)?.0, edge.color))
        });
        match line {
            None => format!("<{name}/>"),
            Some((line, color)) => {
                let color = color.map_or_else(
                    || "<color auto=\"1\"/>".to_owned(),
                    |color| format!("<color rgb=\"{}\"/>", hex(color)),
                );
                format!("<{name} style=\"{line}\">{color}</{name}>")
            }
        }
    };
    let [left, right, top, bottom] = edges.sides;
    format!(
        "<border{}{}>{}{}{}{}{}</border>",
        flag("diagonalUp", edges.rises),
        flag("diagonalDown", edges.falls),
        side("left", left),
        side("right", right),
        side("top", top),
        side("bottom", bottom),
        side("diagonal", edges.diagonal)
    )
}

fn alignment(look: &Look) -> String {
    let mut output = String::from("<alignment");
    let horizontal = match look.horizontal {
        Align::General => "",
        Align::Left => "left",
        Align::Center => "center",
        Align::Right => "right",
        Align::Fill => "fill",
        Align::Justify => "justify",
        Align::Across => "centerContinuous",
        Align::Distributed => "distributed",
    };
    if !horizontal.is_empty() {
        output += &format!(" horizontal=\"{horizontal}\"");
    }
    let vertical = match look.vertical {
        VerticalAlign::Top => "top",
        VerticalAlign::Center => "center",
        VerticalAlign::Bottom => "bottom",
        VerticalAlign::Justify => "justify",
        VerticalAlign::Distributed => "distributed",
    };
    output += &format!(" vertical=\"{vertical}\"");
    // Поворот по часовой стрелке в файле начинается с 91.
    let rotation = match look.rotation {
        Look::STACKED => 255,
        turn if turn < 0 => 90 - turn.max(-90),
        turn => turn.min(90),
    };
    if rotation != 0 {
        output += &format!(" textRotation=\"{rotation}\"");
    }
    output += &flag("wrapText", look.wrap);
    if look.indent > 0 {
        output += &format!(" indent=\"{}\"", look.indent);
    }
    output += &flag("shrinkToFit", look.shrinks);
    output += "/>";
    if !look.is_locked || look.hides_formula {
        output += &format!(
            "<protection locked=\"{}\" hidden=\"{}\"/>",
            u8::from(look.is_locked),
            u8::from(look.hides_formula)
        );
    }
    output
}
