//! Контуры модели в фигуры OpenDocument.

use ro_odf::attribute;
use ro_shapes::{Geometry, Segment, Shade};

/// EMU в одной единице поля: сотая доля пункта.
const UNIT: f64 = 127.0;

/// Элемент `draw:enhanced-geometry` для фигуры размером в EMU.
pub(crate) fn written(
    geometry: &Geometry,
    (width, height): (i64, i64),
    flips: (bool, bool),
) -> String {
    let side = |emu: i64| (emu as f64 / UNIT).max(1.0);
    let (width, height) = (side(width), side(height));
    let kind = match geometry.name() {
        Some("rect") => "rectangle".to_owned(),
        Some("ellipse") => "ellipse".to_owned(),
        Some(name) => format!("ooxml-{name}"),
        None => "non-primitive".to_owned(),
    };
    let outline = geometry.outline_in((width, height), UNIT);
    let mut path = String::new();
    let mut add = |command: &str, numbers: &[f64]| {
        path += command;
        for number in numbers {
            path += &format!(" {}", number.round() as i64);
        }
        path.push(' ');
    };
    for figure in &outline.figures {
        match figure.shade {
            Shade::Normal => {}
            Shade::None => add("F", &[]),
            Shade::Darken => add("H", &[]),
            Shade::DarkenLess => add("I", &[]),
            Shade::Lighten => add("J", &[]),
            Shade::LightenLess => add("K", &[]),
        }
        if !figure.is_stroked {
            add("S", &[]);
        }
        for segment in &figure.segments {
            match segment {
                Segment::Move(x, y) => add("M", &[*x, *y]),
                Segment::Line(x, y) => add("L", &[*x, *y]),
                Segment::Cubic(points) => add("C", points),
                Segment::Close => add("Z", &[]),
            }
        }
        add("N", &[]);
    }
    let whole = |value: f64| value.round() as i64;
    let mut output = format!(
        "<draw:enhanced-geometry svg:viewBox=\"0 0 {} {}\"{}",
        whole(width),
        whole(height),
        attribute("draw:type", &kind)
    );
    if flips.0 {
        output += " draw:mirror-horizontal=\"true\"";
    }
    if flips.1 {
        output += " draw:mirror-vertical=\"true\"";
    }
    let modifiers = geometry.adjustments().into_iter();
    let modifiers: Vec<String> = modifiers.map(|(_, value)| value.to_string()).collect();
    if !modifiers.is_empty() {
        output += &attribute("draw:modifiers", &modifiers.join(" "));
    }
    let area = outline.text.map(|value| whole(value).to_string());
    output += &attribute("draw:text-areas", &area.join(" "));
    output += &attribute("draw:enhanced-path", path.trim_end());
    output + "/>"
}
