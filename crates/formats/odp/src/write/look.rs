//! Заливка, линия, тень и свойства текстовой области.

use ro_odf::attribute;
use ro_odf::units::hex;
use ro_slides::shapes::{
    Arrow, ArrowKind, Color, Dash, Effects, Fill, Gradient, GradientKind, Line, Shadow,
};
use ro_slides::{Anchor, Flow, Shape};

use super::Writer;
use crate::units::{DEGREE, length};

const LINK: &str = " xlink:type=\"simple\" xlink:show=\"embed\" xlink:actuate=\"onLoad\"";

pub(super) fn anchor(own: Anchor) -> &'static str {
    match own {
        Anchor::Top => "top",
        Anchor::Middle => "middle",
        Anchor::Bottom => "bottom",
    }
}

/// Наконечники: название, поле и контур.
fn marker(kind: ArrowKind) -> (&'static str, &'static str, &'static str) {
    match kind {
        ArrowKind::Triangle => ("msArrowEnd", "0 0 210 210", "M105 0l105 210h-210z"),
        ArrowKind::Stealth => (
            "msArrowStealthEnd",
            "0 0 210 210",
            "M105 0l105 210-105-84-105 84z",
        ),
        ArrowKind::Diamond => (
            "msArrowDiamondEnd",
            "0 0 210 210",
            "M105 0l105 105-105 105-105-105z",
        ),
        ArrowKind::Oval => (
            "msArrowOvalEnd",
            "0 0 210 210",
            "M105 0c58 0 105 47 105 105 0 58-47 105-105 105-58 0-105-47-105-105 0-58 47-105 105-105z",
        ),
        ArrowKind::Open => (
            "msArrowOpenEnd",
            "0 0 210 210",
            "M105 0l105 190-30 20-75-140-75 140-30-20z",
        ),
    }
}

impl Writer<'_> {
    /// Цвет и непрозрачность в процентах.
    pub(super) fn color(&self, color: &Color) -> (String, u32) {
        let [red, green, blue, alpha] = color.resolve(&self.theme);
        let opacity = (f64::from(alpha) / 2.55).round() as u32;
        (hex([red, green, blue]), opacity)
    }

    pub(super) fn fill(&mut self, fill: &Fill) -> String {
        match fill {
            Fill::None => " draw:fill=\"none\"".to_owned(),
            Fill::Solid(own) => {
                let (color, opacity) = self.color(own);
                format!(
                    " draw:fill=\"solid\" draw:fill-color=\"{color}\" draw:opacity=\"{opacity}%\""
                )
            }
            Fill::Gradient(own) => self.gradient(own),
            Fill::Pattern { name, front, back } => self.pattern(name, front, back),
            Fill::Picture {
                resource,
                is_tiled,
                tone,
                ..
            } => {
                let Some((address, _)) = self.picture(resource) else {
                    return " draw:fill=\"none\"".to_owned();
                };
                let body = format!("{}{LINK}/>", attribute("xlink:href", &address));
                let name = self.describe("fill-image", "Picture", &body);
                format!(
                    " draw:fill=\"bitmap\" draw:fill-image-name=\"{name}\" style:repeat=\"{}\" draw:opacity=\"{}%\"",
                    if *is_tiled { "repeat" } else { "stretch" },
                    tone.opacity / 1000
                )
            }
        }
    }

    fn gradient(&mut self, own: &Gradient) -> String {
        let shades: Vec<(f64, (String, u32))> = own
            .stops
            .iter()
            .map(|stop| (f64::from(stop.at) / 100_000.0, self.color(&stop.color)))
            .collect();
        let (Some(first), Some(last)) = (shades.first(), shades.last()) else {
            return " draw:fill=\"none\"".to_owned();
        };
        let opacity = shades.iter().map(|(_, (_, own))| own).sum::<u32>() / shades.len() as u32;
        let (style, place, is_inward) = match own.kind {
            GradientKind::Linear { angle, .. } => {
                let angle = (90.0 - f64::from(angle) / DEGREE).rem_euclid(360.0);
                let place = format!(" draw:angle=\"{angle}deg\"");
                ("linear", place, false)
            }
            GradientKind::Circle { focus } => ("radial", center(focus), true),
            GradientKind::Rectangle { focus } => ("rectangular", center(focus), true),
            GradientKind::Shape { focus } => ("rectangular", center(focus), true),
        };
        // У круглых градиентов счёт идёт от края к середине.
        let mut stops: Vec<(f64, &str)> = shades
            .iter()
            .map(|(at, (own, _))| (if is_inward { 1.0 - at } else { *at }, own.as_str()))
            .collect();
        let (start, end) = match is_inward {
            true => (&last.1.0, &first.1.0),
            false => (&first.1.0, &last.1.0),
        };
        if is_inward {
            stops.reverse();
        }
        let mut inner = String::new();
        for (at, own) in stops {
            inner += &format!(
                "<loext:gradient-stop svg:offset=\"{at}\" loext:color-type=\"rgb\" loext:color-value=\"{own}\"/>"
            );
        }
        let body = format!(
            " draw:style=\"{style}\"{place} draw:start-color=\"{start}\" draw:end-color=\"{end}\" \
             draw:start-intensity=\"100%\" draw:end-intensity=\"100%\" draw:border=\"0%\">{inner}</draw:gradient>"
        );
        let name = self.describe("gradient", "Gradient", &body);
        format!(
            " draw:fill=\"gradient\" draw:fill-color=\"{start}\" draw:fill-gradient-name=\"{name}\" draw:opacity=\"{opacity}%\""
        )
    }

    /// Штриховка линиями остаётся штриховкой, точечный узор становится
    /// смешанным цветом.
    fn pattern(&mut self, name: &str, front: &Color, back: &Color) -> String {
        let ((front, opacity), (ground, _)) = (self.color(front), self.color(back));
        let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
        let is_double = has(&["Grid", "Dmnd", "ross", "Check", "trellis", "weave", "plaid"]);
        let angle = if has(&["Dmnd", "diagCross", "trellis", "UpDiag", "upDiag"]) {
            Some(450)
        } else if has(&["DnDiag", "dnDiag"]) {
            Some(1350)
        } else if has(&["orz", "Grid", "cross", "Check", "weave", "plaid"]) {
            Some(0)
        } else if has(&["ert"]) {
            Some(900)
        } else {
            None
        };
        let Some(angle) = angle else {
            let share = name
                .strip_prefix("pct")
                .and_then(|own| own.parse::<u32>().ok());
            let share = share.unwrap_or(50).min(100);
            let color = |text: &str| ro_odf::units::color(text).unwrap_or_default();
            let (a, b) = (color(&front), color(&ground));
            let mix = |at: usize| {
                ((u32::from(a[at]) * share + u32::from(b[at]) * (100 - share)) / 100) as u8
            };
            let mixed = hex([mix(0), mix(1), mix(2)]);
            return format!(
                " draw:fill=\"solid\" draw:fill-color=\"{mixed}\" draw:opacity=\"{opacity}%\""
            );
        };
        let style = if is_double { "double" } else { "single" };
        let body = format!(
            " draw:style=\"{style}\" draw:color=\"{front}\" draw:distance=\"0.1cm\" draw:rotation=\"{angle}\"/>"
        );
        let name = self.describe("hatch", "Hatch", &body);
        format!(
            " draw:fill=\"hatch\" draw:fill-color=\"{ground}\" draw:fill-hatch-name=\"{name}\" \
             draw:fill-hatch-solid=\"true\" draw:opacity=\"{opacity}%\""
        )
    }

    pub(super) fn line(&mut self, line: &Line) -> String {
        let Some(own) = line.fill.color() else {
            return " draw:stroke=\"none\"".to_owned();
        };
        let (color, opacity) = self.color(own);
        let mut output = format!(
            " svg:stroke-width=\"{}\" svg:stroke-color=\"{color}\" svg:stroke-opacity=\"{opacity}%\" \
             draw:stroke-linejoin=\"{}\"",
            length(line.width),
            if line.is_round { "round" } else { "miter" }
        );
        if line.dash == Dash::Solid {
            output += " draw:stroke=\"solid\"";
        } else {
            let sizes = line.dash.pattern();
            let share = |at: usize| sizes.get(at).copied().unwrap_or(1.0) * 100.0;
            let mut body = format!(
                " draw:style=\"rect\" draw:dots1=\"1\" draw:dots1-length=\"{}%\"",
                share(0)
            );
            if sizes.len() > 2 {
                let count = sizes.len() / 2 - 1;
                body += &format!(
                    " draw:dots2=\"{count}\" draw:dots2-length=\"{}%\"",
                    share(2)
                );
            }
            body += &format!(" draw:distance=\"{}%\"/>", share(1));
            let name = self.describe("stroke-dash", "Dash", &body);
            output += &format!(" draw:stroke=\"dash\" draw:stroke-dash=\"{name}\"");
        }
        for (side, arrow) in [("start", line.head), ("end", line.tail)] {
            if let Some(own) = arrow {
                output += &self.arrow(side, own, line.width);
            }
        }
        output
    }

    fn arrow(&mut self, side: &str, own: Arrow, line: i64) -> String {
        let (title, view, path) = marker(own.kind);
        let key = format!("marker{title}");
        if !self.named.contains_key(&key) {
            self.common += &format!(
                "<draw:marker draw:name=\"{title}\" svg:viewBox=\"{view}\" svg:d=\"{path}\"/>"
            );
            self.named.insert(key, title.to_owned());
        }
        let size = line * [2, 3, 5][usize::from(own.width.min(2))];
        let is_centered = matches!(own.kind, ArrowKind::Oval | ArrowKind::Diamond);
        format!(
            " draw:marker-{side}=\"{title}\" draw:marker-{side}-width=\"{}\" draw:marker-{side}-center=\"{is_centered}\"",
            length(size)
        )
    }

    pub(super) fn shadow(&mut self, effects: &Effects) -> String {
        let is_rich =
            effects.glow.is_some() || effects.reflection.is_some() || effects.soft_edge > 0;
        if is_rich {
            self.notice(ro_i18n::Phrase::new(
                "Свечение, отражение и мягкие края не записаны",
                "Glow, reflection and soft edges were not written",
            ));
        }
        let Some(Shadow {
            color,
            blur,
            distance,
            angle,
            ..
        }) = &effects.shadow
        else {
            return " draw:shadow=\"hidden\"".to_owned();
        };
        let (color, opacity) = self.color(color);
        let (sin, cos) = (f64::from(*angle) / DEGREE).to_radians().sin_cos();
        let side = |share: f64| length((*distance as f64 * share).round() as i64);
        format!(
            " draw:shadow=\"visible\" draw:shadow-offset-x=\"{}\" draw:shadow-offset-y=\"{}\" \
             draw:shadow-color=\"{color}\" draw:shadow-opacity=\"{opacity}%\" loext:shadow-blur=\"{}\"",
            side(cos),
            side(sin),
            length(*blur)
        )
    }
}

/// Поля и расположение текста, а отдельно — направление строк.
pub(super) fn body(shape: &Shape) -> (String, &'static str) {
    let [left, top, right, bottom] = shape.insets.map(length);
    let grows = shape.body.grows && !shape.shrinks;
    let mut output = format!(
        " draw:textarea-vertical-align=\"{}\" fo:padding-left=\"{left}\" fo:padding-top=\"{top}\" \
         fo:padding-right=\"{right}\" fo:padding-bottom=\"{bottom}\" fo:wrap-option=\"{}\" \
         draw:auto-grow-height=\"{grows}\" draw:auto-grow-width=\"{}\"",
        anchor(shape.anchor),
        if shape.wraps { "wrap" } else { "no-wrap" },
        !shape.wraps
    );
    if shape.shrinks {
        output += " draw:fit-to-size=\"shrink-to-fit\"";
    }
    let flow = match shape.flow {
        Flow::Horizontal => "lr-tb",
        Flow::Down => "tb-rl",
        Flow::Up => "bt-lr",
    };
    (output, flow)
}

fn center([left, top, right, bottom]: [i32; 4]) -> String {
    let middle = |near: i32, far: i32| {
        // Середина прямоугольника, от которого расходятся круги.
        ((near + (100_000 - far)) / 2000).clamp(0, 100)
    };
    format!(
        " draw:cx=\"{}%\" draw:cy=\"{}%\"",
        middle(left, right),
        middle(top, bottom)
    )
}
