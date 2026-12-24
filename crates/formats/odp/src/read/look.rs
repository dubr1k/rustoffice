//! Заливка, линия, тень и свойства текстовой области.

use ro_codecs::xml::NodeId;
use ro_odf::units::{color, points};
use ro_odf::{Part, Props, Scope, Style};
use ro_shapes::{
    Arrow, ArrowKind, Color, ColorChange, Crop, Dash, Effects, Fill, Gradient, GradientKind, Line,
    Shadow, Stop, Tone,
};
use ro_slides::{Anchor, BodyStyle, EMU_PER_POINT, Flow};

use super::{Place, Reader};
use crate::units::{degrees, emu, share, turn};

const WHOLE: i32 = 100_000;

fn faded(color: [u8; 3], opacity: i32) -> Color {
    let own = Color::rgb(color);
    match opacity.clamp(0, WHOLE) {
        WHOLE => own,
        opacity => own.with(ColorChange::Alpha, opacity),
    }
}

impl Reader<'_> {
    /// Именованное описание: градиент, штриховка, рисунок, пунктир.
    fn named(&self, scope: Scope, family: &str, name: &str) -> Option<&Style> {
        self.file.styles.find(scope, family, name)
    }

    /// Заливка. `None` — о ней ничего не сказано.
    pub(super) fn fill(&mut self, place: Place<'_>, props: &Props) -> Option<Fill> {
        let get = |name: &str| props.get(name).map(String::as_str);
        let opacity = get("draw:opacity").and_then(share).unwrap_or(WHOLE);
        let plain = get("draw:fill-color").and_then(color);
        let kind = get("draw:fill")?;
        let solid = || Fill::Solid(faded(plain.unwrap_or([0x72, 0x9F, 0xCF]), opacity));
        Some(match kind {
            "none" => Fill::None,
            "gradient" => {
                let own = get("draw:fill-gradient-name");
                let own = own.and_then(|name| self.named(place.scope, "gradient", name));
                let own =
                    own.and_then(|own| gradient(self.file.styles.part(own.scope), own, opacity));
                own.map_or_else(solid, Fill::Gradient)
            }
            "hatch" => {
                let own = get("draw:fill-hatch-name");
                let own = own.and_then(|name| self.named(place.scope, "hatch", name));
                let has_back = get("draw:fill-hatch-solid") == Some("true");
                let back = plain.filter(|_| has_back).unwrap_or([255; 3]);
                own.map_or_else(solid, |own| hatch(own, back, opacity))
            }
            "bitmap" => {
                let own = get("draw:fill-image-name");
                let own = own.and_then(|name| self.named(place.scope, "fill-image", name));
                let own = own.map(|own| (own.scope, own.node));
                let data =
                    own.and_then(|(scope, node)| self.picture(self.file.styles.part(scope), node));
                let Some(resource) = data else {
                    return Some(solid());
                };
                let repeat = get("style:repeat").unwrap_or("repeat");
                Fill::Picture {
                    resource,
                    crop: Crop::default(),
                    is_tiled: repeat == "repeat",
                    tone: Tone {
                        opacity: opacity.clamp(0, WHOLE) as u32,
                        ..Tone::default()
                    },
                }
            }
            _ => solid(),
        })
    }

    /// Линия. `None` — о ней ничего не сказано.
    pub(super) fn line(&self, place: Place<'_>, props: &Props) -> Option<Line> {
        let get = |name: &str| props.get(name).map(String::as_str);
        let kind = get("draw:stroke")?;
        if kind == "none" {
            return Some(Line::default());
        }
        let own = get("svg:stroke-color").and_then(color);
        let opacity = get("svg:stroke-opacity").and_then(share);
        let width = get("svg:stroke-width").and_then(emu).unwrap_or(0);
        // Нулевая толщина — тончайшая видимая линия.
        let width = match width {
            ..=0 => 3175,
            known => known.min(20_116_800),
        };
        let dash = get("draw:stroke-dash").filter(|_| kind == "dash");
        let dash = dash.and_then(|name| self.named(place.scope, "stroke-dash", name));
        let arrow = |side: &str| {
            let name = get(&format!("draw:marker-{side}")).filter(|name| !name.is_empty())?;
            let size = get(&format!("draw:marker-{side}-width")).and_then(emu);
            Some(arrow(name, size, width))
        };
        Some(Line {
            fill: Fill::Solid(faded(own.unwrap_or_default(), opacity.unwrap_or(WHOLE))),
            width,
            dash: dash.map_or(Dash::Solid, |own| pattern(own, width)),
            head: arrow("start"),
            tail: arrow("end"),
            is_round: get("draw:stroke-linejoin") == Some("round"),
        })
    }
}

/// Тень фигуры.
pub(super) fn effects(props: &Props) -> Effects {
    let get = |name: &str| props.get(name).map(String::as_str);
    if get("draw:shadow") != Some("visible") {
        return Effects::default();
    }
    let size = |name: &str| get(name).and_then(emu).unwrap_or(0) as f64;
    let (x, y) = (size("draw:shadow-offset-x"), size("draw:shadow-offset-y"));
    let own = get("draw:shadow-color").and_then(color).unwrap_or([128; 3]);
    let opacity = get("draw:shadow-opacity").and_then(share);
    let blur = get("loext:shadow-blur").or_else(|| get("draw:shadow-blur"));
    Effects {
        shadow: Some(Shadow {
            color: faded(own, opacity.unwrap_or(WHOLE)),
            blur: blur.and_then(emu).unwrap_or(0).max(0),
            distance: x.hypot(y).round() as i64,
            angle: turn(y.atan2(x).to_degrees()) as i32,
            scale: (WHOLE, WHOLE),
        }),
        ..Effects::default()
    }
}

/// Текстовая область. Все свойства записываются прямо.
pub(super) fn body(props: &Props, paragraph: &Props) -> BodyStyle {
    let get = |name: &str| props.get(name).map(String::as_str);
    let inset = |side: &str, usual: i64| {
        let own = get(&format!("fo:padding-{side}")).or_else(|| get("fo:padding"));
        Some(own.and_then(emu).unwrap_or(usual).clamp(0, 51_206_400))
    };
    let is_free = get("draw:auto-grow-width") == Some("true");
    let direction = paragraph.get("style:writing-mode").map(String::as_str);
    let direction = direction.or_else(|| get("style:writing-mode"));
    BodyStyle {
        anchor: Some(match get("draw:textarea-vertical-align") {
            Some("middle") => Anchor::Middle,
            Some("bottom") => Anchor::Bottom,
            _ => Anchor::Top,
        }),
        insets: [
            inset("left", 90_000),
            inset("top", 45_000),
            inset("right", 90_000),
            inset("bottom", 45_000),
        ],
        flow: Some(match direction {
            Some("tb-rl" | "tb") => Flow::Down,
            Some("bt-lr") => Flow::Up,
            _ => Flow::Horizontal,
        }),
        wraps: Some(!is_free && get("fo:wrap-option") != Some("no-wrap")),
        grows: get("draw:auto-grow-height") == Some("true"),
        shrinks: (get("draw:fit-to-size") == Some("shrink-to-fit")).then_some(true),
        ..BodyStyle::default()
    }
}

fn gradient(part: &Part, own: &Style, opacity: i32) -> Option<Gradient> {
    let get = |name: &str| own.own(name);
    let shade = |name: &str, power: &str| {
        let [red, green, blue] = get(name).and_then(color)?;
        let power = get(power).and_then(share).unwrap_or(WHOLE).clamp(0, WHOLE);
        let dim = |part: u8| (i64::from(part) * i64::from(power) / i64::from(WHOLE)) as u8;
        Some([dim(red), dim(green), dim(blue)])
    };
    let start = shade("draw:start-color", "draw:start-intensity");
    let end = shade("draw:end-color", "draw:end-intensity");
    let mut stops: Vec<(f64, [u8; 3])> = part
        .elements(own.node)
        .filter(|node| part.name(*node).1 == "gradient-stop")
        .filter_map(|node| stop(part, node))
        .collect();
    if stops.len() < 2 {
        stops = vec![(0.0, start?), (1.0, end?)];
    }
    let border = get("draw:border").and_then(share).unwrap_or(0);
    let border = f64::from(border.clamp(0, WHOLE)) / f64::from(WHOLE);
    let kind = get("draw:style").unwrap_or("linear");
    let angle = get("draw:angle").and_then(degrees).unwrap_or(0.0);
    let place = |at: f64| border + (1.0 - border) * at;
    let stops: Vec<(f64, [u8; 3])> = match kind {
        "linear" => stops.iter().map(|(at, own)| (place(*at), *own)).collect(),
        "axial" => {
            // От середины к обоим краям.
            let half = stops.iter().map(|(at, own)| (place(*at) / 2.0, *own));
            let left = half.clone().rev().map(|(at, own)| (0.5 - at, own));
            left.chain(half.skip(1).map(|(at, own)| (0.5 + at, own)))
                .collect()
        }
        // Остальные идут от края к середине.
        _ => stops
            .iter()
            .rev()
            .map(|(at, own)| (1.0 - place(*at), *own))
            .collect(),
    };
    let center = |name: &str| get(name).and_then(share).unwrap_or(50_000).clamp(0, WHOLE);
    let (x, y) = (center("draw:cx"), center("draw:cy"));
    let focus = [x, y, WHOLE - x, WHOLE - y];
    Some(Gradient {
        kind: match kind {
            "linear" | "axial" => GradientKind::Linear {
                angle: turn(90.0 - angle) as i32,
                scaled: false,
            },
            "square" | "rectangular" => GradientKind::Rectangle { focus },
            _ => GradientKind::Circle { focus },
        },
        stops: stops
            .into_iter()
            .map(|(at, own)| Stop {
                at: (at.clamp(0.0, 1.0) * f64::from(WHOLE)).round() as u32,
                color: faded(own, opacity),
            })
            .collect(),
        turns: true,
    })
}

fn stop(part: &Part, node: NodeId) -> Option<(f64, [u8; 3])> {
    let at = part
        .attribute(node, "svg:offset")?
        .trim()
        .parse::<f64>()
        .ok()?;
    let own = part.attribute(node, "loext:color-value")?;
    Some((at.clamp(0.0, 1.0), color(&own)?))
}

fn hatch(own: &Style, back: [u8; 3], opacity: i32) -> Fill {
    let angle = own.own("draw:rotation").and_then(degrees).unwrap_or(0.0);
    let angle = angle.rem_euclid(180.0);
    let is_near = |wanted: f64| (angle - wanted).abs() < 22.5;
    let is_double = own.own("draw:style").is_some_and(|kind| kind != "single");
    let name = match (is_double, is_near(45.0), is_near(135.0), is_near(90.0)) {
        (true, true, ..) | (true, _, true, _) => "openDmnd",
        (true, ..) => "smGrid",
        (false, true, ..) => "wdUpDiag",
        (false, _, true, _) => "wdDnDiag",
        (false, _, _, true) => "vert",
        _ => "horz",
    };
    let front = own.own("draw:color").and_then(color).unwrap_or_default();
    Fill::Pattern {
        name: name.to_owned(),
        front: faded(front, opacity),
        back: faded(back, opacity),
    }
}

/// Пунктир по длинам штрихов. Длины бывают в долях толщины и в единицах.
fn pattern(own: &Style, width: i64) -> Dash {
    let width = (width as f64 / EMU_PER_POINT as f64).max(0.25);
    let size = |name: &str| {
        let text = own.own(name)?;
        let part = ro_odf::units::percent(text).map(|share| share / 100.0);
        part.or_else(|| Some(points(text)? / width))
    };
    let count = |name: &str| own.own(name).and_then(|text| text.parse::<u32>().ok());
    let first = size("draw:dots1-length").unwrap_or(1.0);
    let second = size("draw:dots2-length").unwrap_or(1.0);
    let gap = size("draw:distance").unwrap_or(1.0);
    let dots = count("draw:dots2").unwrap_or(0);
    let is_wide = gap > 2.0;
    let long = first.max(if dots > 0 { second } else { 0.0 });
    let is_mixed = dots > 0 && (first - second).abs() > 0.5;
    match (is_mixed, dots.max(count("draw:dots1").unwrap_or(1))) {
        (true, 2..) if is_wide => Dash::LongDashDotDot,
        (true, 2..) => Dash::SystemDashDotDot,
        (true, _) if long > 6.0 => Dash::LongDashDot,
        (true, _) if is_wide => Dash::DashDot,
        (true, _) => Dash::SystemDashDot,
        _ if long <= 1.5 && is_wide => Dash::Dot,
        _ if long <= 1.5 => Dash::SystemDot,
        _ if long > 6.0 => Dash::LongDash,
        _ if is_wide => Dash::Dash,
        _ => Dash::SystemDash,
    }
}

fn arrow(name: &str, size: Option<i64>, line: i64) -> Arrow {
    let has = |words: &[&str]| words.iter().any(|word| name.contains(word));
    let kind = if has(&["Oval", "Circle", "circle"]) {
        ArrowKind::Oval
    } else if has(&["Diamond", "Square"]) {
        ArrowKind::Diamond
    } else if has(&["Stealth", "Concave", "concave"]) {
        ArrowKind::Stealth
    } else if has(&["Open", "open", "Line_20", "Lines"]) {
        ArrowKind::Open
    } else {
        ArrowKind::Triangle
    };
    let ratio = size.map_or(3.0, |size| size as f64 / line.max(1) as f64);
    let step = match ratio {
        ..2.5 => 0,
        ..4.0 => 1,
        _ => 2,
    };
    Arrow {
        kind,
        width: step,
        length: step,
    }
}
