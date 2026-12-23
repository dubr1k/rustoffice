//! Оформление ячейки.

use ro_ledger::{Align, Edge, Look, Script, Underline, VerticalAlign};
use ro_odf::units::{color, line, percent, points};
use ro_odf::{Look as Whole, Props, Scope, Styles};
use ro_sheets::BorderLine;

use super::Reader;
use crate::{INDENT, number};

/// Меняет шрифт свойствами текста.
pub(super) fn font(styles: &Styles, props: &Props, font: &mut ro_ledger::Font) {
    let get = |name: &str| props.get(name).map(String::as_str);
    if let Some(name) = styles.font(props).filter(|name| !name.is_empty()) {
        font.name = name;
    }
    if let Some(size) = get("fo:font-size") {
        let size = points(size).or_else(|| Some(font.size * percent(size)? / 100.0));
        font.size = size.unwrap_or(font.size).clamp(1.0, 409.0);
    }
    if let Some(weight) = get("fo:font-weight") {
        font.bold = weight == "bold" || weight.parse::<u32>().is_ok_and(|own| own >= 600);
    }
    if let Some(slant) = get("fo:font-style") {
        font.italic = slant != "normal";
    }
    if let Some(kind) = get("style:text-underline-style") {
        font.underline = match kind {
            "none" => Underline::None,
            _ if get("style:text-underline-type") == Some("double") => Underline::Double,
            _ => Underline::Single,
        };
    }
    if let Some(kind) = get("style:text-line-through-style") {
        font.strike = kind != "none";
    }
    if let Some(place) = get("style:text-position") {
        let shift = place.split_whitespace().next().unwrap_or_default();
        let share = percent(shift).unwrap_or(0.0);
        font.script = match shift {
            "super" => Script::Above,
            "sub" => Script::Below,
            _ if share > 0.0 => Script::Above,
            _ if share < 0.0 => Script::Below,
            _ => Script::Normal,
        };
    }
    if let Some(own) = get("fo:color") {
        // Чёрный текст по умолчанию — это цвет окна, а не выбор автора.
        font.color = color(own).filter(|own| *own != [0; 3]);
    }
    if get("style:use-window-font-color") == Some("true") {
        font.color = None;
    }
}

/// Линия границы из толщины и рисунка.
pub(super) fn edge(text: &str) -> Option<Edge> {
    let (width, stroke, color) = line(text)?;
    let line = match stroke.as_str() {
        "double" | "double-thin" => BorderLine::Double,
        "dotted" => BorderLine::Dotted,
        "dashed" if width > 1.4 => BorderLine::MediumDashed,
        "dashed" | "fine-dashed" => BorderLine::Dashed,
        "dash-dot" if width > 1.4 => BorderLine::MediumDashDot,
        "dash-dot" => BorderLine::DashDot,
        "dash-dot-dot" if width > 1.4 => BorderLine::MediumDashDotDot,
        "dash-dot-dot" => BorderLine::DashDotDot,
        _ if width < 0.4 => BorderLine::Hair,
        _ if width < 1.3 => BorderLine::Thin,
        _ if width < 2.2 => BorderLine::Medium,
        _ => BorderLine::Thick,
    };
    Some(Edge {
        line,
        // Чёрная линия автоматическая, как у новых границ в Excel.
        color: color.filter(|color| *color != [0; 3]),
    })
}

/// Границы: сначала общая запись, поверх неё стороны.
pub(super) fn sides(get: impl Fn(&str) -> Option<String>) -> [Option<Edge>; 4] {
    let whole = get("fo:border");
    ["left", "right", "top", "bottom"].map(|side| {
        let own = get(&format!("fo:border-{side}"));
        edge(own.as_ref().or(whole.as_ref())?)
    })
}

impl Reader<'_> {
    /// Номер оформления по имени стиля.
    pub(super) fn look(&mut self, name: &str) -> usize {
        if name == "Default" {
            return 0;
        }
        if let Some(index) = self.looks.get(name) {
            return *index;
        }
        let look = self.cell_look(Scope::Content, name);
        let index = self.ledger.look(look);
        self.looks.insert(name.to_owned(), index);
        index
    }

    pub(super) fn cell_look(&self, scope: Scope, name: &str) -> Look {
        let styles = &self.file.styles;
        let whole = styles.look(scope, "table-cell", Some(name));
        let mut look = Look::default();
        // Без указаний кегль OpenDocument — 10.
        look.font.size = 10.0;
        if let Some(props) = whole.group("text") {
            font(styles, props, &mut look.font);
        }
        let mut lineage = styles.lineage(scope, "table-cell", name);
        let format = lineage.find_map(|style| style.own("style:data-style-name"));
        if let Some(code) = format.and_then(|name| number::code(styles, scope, name)) {
            look.number = code;
        }
        place(&whole, &mut look);
        look
    }
}

/// Заливка, границы, выравнивание и защита.
fn place(whole: &Whole, look: &mut Look) {
    let cell = |name: &str| whole.get("table-cell", name);
    look.fill = cell("fo:background-color").and_then(color);
    look.edges.sides = sides(|name| cell(name).map(str::to_owned));
    let falls = cell("style:diagonal-tl-br").and_then(edge);
    let rises = cell("style:diagonal-bl-tr").and_then(edge);
    (look.edges.rises, look.edges.falls) = (rises.is_some(), falls.is_some());
    look.edges.diagonal = rises.or(falls);
    let align = whole.get("paragraph", "fo:text-align");
    look.horizontal = match (cell("style:text-align-source"), align) {
        _ if cell("style:repeat-content") == Some("true") => Align::Fill,
        (Some("value-type"), _) | (_, None) => Align::General,
        (_, Some("center")) => Align::Center,
        (_, Some("end" | "right")) => Align::Right,
        (_, Some("justify")) => Align::Justify,
        _ => Align::Left,
    };
    look.vertical = match cell("style:vertical-align") {
        Some("top") => VerticalAlign::Top,
        Some("middle") => VerticalAlign::Center,
        Some("justify") => VerticalAlign::Justify,
        _ => VerticalAlign::Bottom,
    };
    if matches!(look.horizontal, Align::Left | Align::Right) {
        let margin = whole.get("paragraph", "fo:margin-left").and_then(points);
        look.indent = (margin.unwrap_or(0.0) / INDENT).round().clamp(0.0, 250.0) as u8;
    }
    look.wrap = cell("fo:wrap-option") == Some("wrap");
    look.shrinks = cell("style:shrink-to-fit") == Some("true");
    let angle = cell("style:rotation-angle").map(|own| own.trim_end_matches("deg"));
    let angle = angle.and_then(|own| own.trim().parse::<f64>().ok());
    let angle = angle.unwrap_or(0.0).rem_euclid(360.0);
    look.rotation = match angle {
        _ if cell("style:direction") == Some("ttb") => Look::STACKED,
        own if own <= 90.0 => own.round() as i16,
        // Excel не поворачивает дальше вертикали.
        own if own < 180.0 => 90,
        own if own < 270.0 => -90,
        own => (own - 360.0).round() as i16,
    };
    if let Some(kind) = cell("style:cell-protect") {
        look.is_locked = kind.contains("protected");
        look.hides_formula = kind.contains("formula-hidden") || kind.contains("hidden-and");
    }
}
