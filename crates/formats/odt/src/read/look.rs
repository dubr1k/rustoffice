//! Свойства символов и абзацев.

use ro_manuscript::{
    Align, Edge, Leading, Line, ParagraphLook, Script, Stroke, Tab, TabAlign, TextLook, Underline,
};
use ro_odf::units::{color, line, percent, points, twips};
use ro_odf::{Props, Style, Styles};

/// Свойства символов самого стиля, без предков.
pub(super) fn text(sheet: &Styles, style: &Style) -> TextLook {
    let Some(props) = style.groups.get("text") else {
        return TextLook::default();
    };
    let get = |name: &str| props.get(name).map(String::as_str);
    let mut look = TextLook {
        font: sheet.font(props).filter(|font| !font.is_empty()),
        half_points: get("fo:font-size").and_then(|size| size_of(sheet, style, size)),
        bold: get("fo:font-weight").map(|weight| {
            let number = weight.parse::<u32>().unwrap_or(400);
            weight == "bold" || number >= 600
        }),
        italic: get("fo:font-style").map(|slant| slant != "normal"),
        underline: underline(props),
        caps: get("fo:text-transform").map(|kind| kind == "uppercase"),
        small_caps: get("fo:font-variant").map(|kind| kind == "small-caps"),
        hidden: get("text:display").map(|kind| kind == "none"),
        color: get("fo:color").and_then(color),
        background: get("fo:background-color").and_then(color),
        spacing: get("fo:letter-spacing").and_then(|size| match size {
            "normal" => Some(0),
            size => twips(size),
        }),
        language: get("fo:language").and_then(|language| {
            let country = get("fo:country").filter(|country| *country != "none");
            match (language, country) {
                ("none" | "zxx", _) => None,
                (language, Some(country)) => Some(format!("{language}-{country}")),
                (language, None) => Some(language.to_owned()),
            }
        }),
        ..TextLook::default()
    };
    if get("style:use-window-font-color") == Some("true") {
        look.color = None;
    }
    if let Some(kind) = get("style:text-line-through-style") {
        let is_struck = kind != "none";
        let is_double = get("style:text-line-through-type") == Some("double");
        look.strike = Some(is_struck && !is_double);
        look.double_strike = is_double.then_some(is_struck);
    }
    if let Some(place) = get("style:text-position") {
        raise(place, &mut look);
    }
    look
}

/// Кегль в половинах пункта. Доля считается от кегля предка.
fn size_of(sheet: &Styles, style: &Style, size: &str) -> Option<u16> {
    let half = |points: f64| (points * 2.0).round().clamp(2.0, 3276.0) as u16;
    if let Some(size) = points(size) {
        return Some(half(size));
    }
    let mut share = percent(size)? / 100.0;
    for family in ["paragraph", "text"] {
        let Some(parent) = style.parent.as_deref() else {
            break;
        };
        for style in sheet.lineage(style.scope, family, parent) {
            let Some(size) = style.get("text", "fo:font-size") else {
                continue;
            };
            match (points(size), percent(size)) {
                (Some(size), _) => return Some(half(size * share)),
                (None, Some(own)) => share *= own / 100.0,
                _ => {}
            }
        }
    }
    let base = sheet.default("paragraph");
    let base = base.and_then(|style| points(style.get("text", "fo:font-size")?));
    Some(half(base.unwrap_or(12.0) * share))
}

fn underline(props: &Props) -> Option<Underline> {
    let get = |name: &str| props.get(name).map(String::as_str);
    let kind = get("style:text-underline-style")?;
    let is_double = get("style:text-underline-type") == Some("double");
    let is_bold = matches!(
        get("style:text-underline-width"),
        Some("bold" | "thick" | "heavy")
    );
    Some(match kind {
        "none" => Underline::None,
        "dotted" => Underline::Dotted,
        "dash" | "long-dash" | "dot-dash" | "dot-dot-dash" => Underline::Dashed,
        "wave" => Underline::Wave,
        _ if is_double => Underline::Double,
        _ if is_bold => Underline::Thick,
        _ if get("style:text-underline-mode") == Some("skip-white-space") => Underline::Words,
        _ => Underline::Single,
    })
}

/// `super 58%` — индекс, `15% 100%` — сдвиг без уменьшения.
fn raise(place: &str, look: &mut TextLook) {
    let mut words = place.split_whitespace();
    let (shift, size) = (words.next().unwrap_or_default(), words.next());
    let is_small = size.and_then(percent).is_some_and(|size| size < 95.0);
    let share = percent(shift).unwrap_or_default();
    look.script = match shift {
        "super" => Some(Script::Above),
        "sub" => Some(Script::Below),
        _ if share > 0.0 && is_small => Some(Script::Above),
        _ if share < 0.0 && is_small => Some(Script::Below),
        _ => Some(Script::Normal),
    };
    if !is_small && share != 0.0 {
        let half_points = f64::from(look.half_points.unwrap_or(24));
        look.raise = Some((half_points * share / 100.0).round() as i32);
    }
}

/// Свойства абзаца самого стиля, без предков.
pub(super) fn paragraph(sheet: &Styles, style: &Style) -> ParagraphLook {
    let mut look = ParagraphLook::default();
    let Some(props) = style.groups.get("paragraph") else {
        return look;
    };
    let get = |name: &str| props.get(name).map(String::as_str);
    let length = |name: &str| get(name).and_then(twips);
    let whole = length("fo:margin");
    look.align = get("fo:text-align").and_then(align);
    look.before = length("fo:margin-top").or(whole);
    look.after = length("fo:margin-bottom").or(whole);
    look.start = length("fo:margin-left").or(whole);
    look.end = length("fo:margin-right").or(whole);
    look.first = length("fo:text-indent");
    look.leading = leading(props);
    look.page_break = get("fo:break-before").map(|kind| kind == "page");
    look.keep_next = get("fo:keep-with-next").map(|kind| kind == "always");
    look.keep_lines = get("fo:keep-together").map(|kind| kind == "always");
    let lines = get("fo:widows").or(get("fo:orphans"));
    look.widow_control = lines.and_then(|lines| Some(lines.parse::<u32>().ok()? > 1));
    look.contextual = get("style:contextual-spacing").map(|kind| kind == "true");
    look.fill = get("fo:background-color").and_then(color);
    look.edges = edges(props);
    look.tabs = tabs(sheet, style, look.start.unwrap_or_default());
    look
}

pub(super) fn align(name: &str) -> Option<Align> {
    Some(match name {
        "start" | "left" => Align::Start,
        "center" => Align::Center,
        "end" | "right" => Align::End,
        "justify" => Align::Justify,
        _ => return None,
    })
}

fn leading(props: &Props) -> Option<Leading> {
    let get = |name: &str| props.get(name).map(String::as_str);
    if let Some(size) = get("style:line-height-at-least").and_then(twips) {
        return Some(Leading::AtLeast(size));
    }
    match get("fo:line-height")? {
        "normal" => Some(Leading::Lines(240)),
        value => {
            let lines = percent(value).map(|share| Leading::Lines((share * 2.4).round() as i32));
            lines.or_else(|| twips(value).map(Leading::Exactly))
        }
    }
}

/// Линии рамки: сверху, справа, снизу, слева.
pub(super) fn edges(props: &Props) -> [Option<Edge>; 4] {
    let get = |name: &str, side: &str| {
        let own = props.get(&format!("{name}-{side}"));
        own.or_else(|| props.get(name)).map(String::as_str)
    };
    ["top", "right", "bottom", "left"].map(|side| {
        let (width, stroke, color) = line(get("fo:border", side)?)?;
        let space = get("fo:padding", side).and_then(points).unwrap_or_default();
        Some(Edge {
            stroke: match stroke.as_str() {
                "dotted" => Stroke::Dotted,
                "dashed" | "dash-dot" | "dash-dot-dot" => Stroke::Dashed,
                name if name.starts_with("double") => Stroke::Double,
                _ if width >= 2.25 => Stroke::Thick,
                _ => Stroke::Single,
            },
            width: (width * 8.0).round().clamp(2.0, 96.0) as u16,
            color,
            space: space.round().clamp(0.0, 31.0) as u16,
        })
    })
}

fn tabs(sheet: &Styles, style: &Style, start: i32) -> Vec<Tab> {
    let part = sheet.part(style.scope);
    let stops = part
        .child(style.node, "style:paragraph-properties")
        .and_then(|node| part.child(node, "style:tab-stops"));
    let Some(stops) = stops else {
        return Vec::new();
    };
    let one = |node| {
        let get = |name: &str| part.attribute(node, name);
        let leader = get("style:leader-style").filter(|kind| kind != "none");
        let text = get("style:leader-text").unwrap_or_default();
        Some(Tab {
            // Позиция отсчитывается от отступа абзаца, а у Word — от поля.
            place: twips(&get("style:position")?)?.saturating_add(start),
            align: match get("style:type").as_deref() {
                Some("center") => TabAlign::Center,
                Some("right") => TabAlign::End,
                Some("char") => TabAlign::Decimal,
                _ => TabAlign::Start,
            },
            leader: match (leader.as_deref(), text.as_str()) {
                (None, _) => Line::None,
                (Some("dotted"), _) | (_, ".") => Line::Dots,
                (Some("dash"), _) | (_, "-") => Line::Dashes,
                _ => Line::Solid,
            },
        })
    };
    let stops = part.children(stops, "style:tab-stop");
    let mut tabs: Vec<Tab> = stops.filter_map(one).collect();
    tabs.sort_by_key(|tab| tab.place);
    tabs
}
