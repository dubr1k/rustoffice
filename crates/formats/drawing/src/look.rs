//! Чтение цвета, заливки, линии и геометрии в общую модель вида.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::ns;
use ro_shapes::{
    Arrow, ArrowKind, Base, Change, Color, ColorChange, Crop, Dash, Definition, Fill, Geometry,
    Gradient, GradientKind, Guide, Line, PathDefinition, Shade, Slot, Step, Stop, Tone,
};

use crate::children::{Children, LINE};
use crate::parse_hex;

pub(crate) fn number<T: std::str::FromStr>(tree: &XmlTree, node: NodeId, name: &str) -> Option<T> {
    tree.attribute(node, name)?.trim().parse().ok()
}

/// Величина в стотысячных долях. Встречается и запись с процентом.
pub(crate) fn share(tree: &XmlTree, node: NodeId, name: &str) -> Option<i32> {
    let value = tree.attribute(node, name)?;
    match value.trim().strip_suffix('%') {
        Some(percent) => {
            let percent: f64 = percent.parse().ok()?;
            Some((percent * 1000.0).round() as i32)
        }
        None => value.trim().parse().ok(),
    }
}

/// Что подставить вместо ссылок внутри описания.
#[derive(Clone, Copy)]
pub struct Context<'a> {
    pub tree: &'a XmlTree,
    /// Цвет, который заменяет `phClr` в стилях темы.
    pub color: Option<&'a Color>,
    /// Часть файла по идентификатору отношения.
    pub resource: &'a dyn Fn(&str) -> Option<String>,
}

impl<'a> Context<'a> {
    pub fn new(tree: &'a XmlTree, resource: &'a dyn Fn(&str) -> Option<String>) -> Self {
        Self {
            tree,
            color: None,
            resource,
        }
    }

    pub(crate) fn child(&self, node: NodeId, name: &str) -> Option<NodeId> {
        self.tree.child(node, ns::DRAWING, name)
    }

    /// Цвет, записанный внутри элемента.
    pub fn color_in(&self, node: NodeId) -> Option<Color> {
        self.tree
            .elements(node)
            .find_map(|child| self.color_at(child))
    }

    fn color_at(&self, node: NodeId) -> Option<Color> {
        let tree = self.tree;
        let value = tree.attribute(node, "val");
        let mut color = match tree.local_name(node) {
            "srgbClr" => Color::rgb(parse_hex(&value?)?),
            "sysClr" => Color::rgb(system(tree, node, &value?)?),
            "prstClr" => Color::rgb(named(&value?)?),
            "schemeClr" if value.as_deref() == Some("phClr") => self.color?.clone(),
            "schemeClr" => Color::theme(Slot::parse(&value?)?),
            "scrgbClr" => {
                let part = |name| {
                    let share = f64::from(share(tree, node, name)?) / 100_000.0;
                    // Доли записаны в линейной яркости.
                    let value = match share <= 0.003_130_8 {
                        true => share * 12.92,
                        false => 1.055 * share.powf(1.0 / 2.4) - 0.055,
                    };
                    Some((value.clamp(0.0, 1.0) * 255.0).round() as u8)
                };
                Color::rgb([part("r")?, part("g")?, part("b")?])
            }
            "hslClr" => {
                let hue: i32 = number(tree, node, "hue")?;
                // Из чистого красного: оттенок, насыщенность и светлота.
                Color::rgb([255, 0, 0])
                    .with(ColorChange::HueShift, hue)
                    .with(ColorChange::SaturationScale, share(tree, node, "sat")?)
                    .with(ColorChange::LightScale, share(tree, node, "lum")? * 2)
            }
            _ => return None,
        };
        for change in tree.elements(node) {
            let kind = ColorChange::parse(tree.local_name(change));
            if let (Some(kind), Some(amount)) = (kind, share(tree, change, "val")) {
                color.changes.push(Change { kind, amount });
            }
        }
        Some(color)
    }

    /// Заливка среди дочерних элементов. `None` — она не задана.
    pub fn fill(&self, parent: NodeId) -> Option<Fill> {
        self.tree
            .elements(parent)
            .find_map(|child| self.fill_at(child))
    }

    pub fn fill_at(&self, node: NodeId) -> Option<Fill> {
        let tree = self.tree;
        Some(match tree.local_name(node) {
            "noFill" => Fill::None,
            "solidFill" => Fill::Solid(self.color_in(node)?),
            "gradFill" => Fill::Gradient(self.gradient(node)?),
            "blipFill" => self.picture(node)?,
            "pattFill" => {
                let color = |name: &str, or: [u8; 3]| {
                    let found = self.child(node, name).and_then(|node| self.color_in(node));
                    found.unwrap_or(Color::rgb(or))
                };
                Fill::Pattern {
                    name: tree.attribute(node, "prst")?.into_owned(),
                    front: color("fgClr", [0, 0, 0]),
                    back: color("bgClr", [255, 255, 255]),
                }
            }
            _ => return None,
        })
    }

    fn gradient(&self, node: NodeId) -> Option<Gradient> {
        let tree = self.tree;
        let list = self.child(node, "gsLst")?;
        let stops = tree.children_named(list, ns::DRAWING, "gs");
        let mut stops: Vec<Stop> = stops
            .filter_map(|stop| {
                Some(Stop {
                    at: share(tree, stop, "pos")?.clamp(0, 100_000) as u32,
                    color: self.color_in(stop)?,
                })
            })
            .collect();
        stops.sort_by_key(|stop| stop.at);
        if stops.is_empty() {
            return None;
        }
        let kind = match (self.child(node, "path"), self.child(node, "lin")) {
            (Some(path), _) => {
                let focus = self.child(path, "fillToRect");
                let side = |name| focus.and_then(|node| share(tree, node, name)).unwrap_or(0);
                let focus = [side("l"), side("t"), side("r"), side("b")];
                match tree.attribute(path, "path").as_deref() {
                    Some("circle") => GradientKind::Circle { focus },
                    Some("shape") => GradientKind::Shape { focus },
                    _ => GradientKind::Rectangle { focus },
                }
            }
            (None, line) => GradientKind::Linear {
                angle: line.and_then(|node| number(tree, node, "ang")).unwrap_or(0),
                scaled: line.and_then(|node| flag(tree, node, "scaled")) == Some(true),
            },
        };
        Some(Gradient {
            kind,
            stops,
            turns: flag(tree, node, "rotWithShape") != Some(false),
        })
    }

    fn picture(&self, node: NodeId) -> Option<Fill> {
        let tree = self.tree;
        let blip = self.child(node, "blip")?;
        let id = tree.attribute_ns(blip, ns::REL, "embed")?;
        Some(Fill::Picture {
            resource: (self.resource)(&id)?,
            crop: self.crop(node),
            is_tiled: self.child(node, "tile").is_some(),
            tone: self.tone(node),
        })
    }

    /// Прозрачность и перекраска изображения из `blipFill`.
    pub fn tone(&self, node: NodeId) -> Tone {
        let tree = self.tree;
        let Some(blip) = self.child(node, "blip") else {
            return Tone::default();
        };
        let opacity = self
            .child(blip, "alphaModFix")
            .and_then(|node| share(tree, node, "amt"));
        let duotone = self.child(blip, "duotone").and_then(|node| {
            let mut colors = tree.elements(node).filter_map(|node| self.color_at(node));
            Some(Box::new([colors.next()?, colors.next()?]))
        });
        Tone {
            opacity: opacity.unwrap_or(100_000).clamp(0, 100_000) as u32,
            duotone,
            correction: crate::picture::correction(tree, blip),
        }
    }

    /// Обрезка изображения из `blipFill`.
    pub fn crop(&self, node: NodeId) -> Crop {
        let source = self.child(node, "srcRect");
        let side = |name| {
            let value = source.and_then(|node| share(self.tree, node, name));
            value.unwrap_or(0)
        };
        Crop {
            left: side("l"),
            top: side("t"),
            right: side("r"),
            bottom: side("b"),
        }
    }

    /// Линия поверх базовой: незаданные свойства остаются прежними.
    pub fn line(&self, node: NodeId, base: &Line) -> Line {
        let tree = self.tree;
        let arrow = |name: &str, base: Option<Arrow>| {
            let Some(node) = self.child(node, name) else {
                return base;
            };
            let kind = match tree.attribute(node, "type")?.as_ref() {
                "triangle" => ArrowKind::Triangle,
                "stealth" => ArrowKind::Stealth,
                "diamond" => ArrowKind::Diamond,
                "oval" => ArrowKind::Oval,
                "arrow" => ArrowKind::Open,
                _ => return None,
            };
            let size = |name| match tree.attribute(node, name).as_deref() {
                Some("sm") => 0,
                Some("lg") => 2,
                _ => 1,
            };
            Some(Arrow {
                kind,
                width: size("w"),
                length: size("len"),
            })
        };
        let dash = self
            .child(node, "prstDash")
            .and_then(|node| Dash::parse(&tree.attribute(node, "val")?))
            .or_else(|| {
                self.child(node, "custDash")
                    .map(|node| own_dash(tree, node))
            });
        Line {
            fill: self.fill(node).unwrap_or_else(|| base.fill.clone()),
            width: number(tree, node, "w").unwrap_or(base.width),
            dash: dash.unwrap_or(base.dash),
            head: arrow("headEnd", base.head),
            tail: arrow("tailEnd", base.tail),
            is_round: match tree.attribute(node, "cap").as_deref() {
                Some(cap) => cap == "rnd",
                None => base.is_round,
            },
        }
    }

    /// Геометрия из `spPr`.
    pub fn geometry(&self, properties: NodeId) -> Option<Geometry> {
        let tree = self.tree;
        if let Some(node) = self.child(properties, "prstGeom") {
            let list = self.child(node, "avLst");
            let guides = list.into_iter().flat_map(|list| self.guides(list));
            let adjust = guides.filter_map(|guide| match guide.formula.as_slice() {
                [action, value] if action == "val" => {
                    let value: f64 = value.parse().ok()?;
                    Some((guide.name, value.round() as i64))
                }
                _ => None,
            });
            return Some(Geometry::Preset {
                name: tree.attribute(node, "prst")?.into_owned(),
                adjust: adjust.collect(),
            });
        }
        let node = self.child(properties, "custGeom")?;
        let list = |name: &str| {
            let list = self.child(node, name);
            list.into_iter()
                .flat_map(|list| self.guides(list))
                .collect()
        };
        let text = self.child(node, "rect").and_then(|node| {
            let side = |name| tree.attribute(node, name).map(|side| side.into_owned());
            Some([side("l")?, side("t")?, side("r")?, side("b")?])
        });
        let paths = self.child(node, "pathLst").into_iter().flat_map(|list| {
            tree.children_named(list, ns::DRAWING, "path")
                .map(|path| self.path(path))
        });
        Some(Geometry::Custom(
            Definition {
                adjust: list("avLst"),
                guides: list("gdLst"),
                handles: Vec::new(),
                text,
                paths: paths.collect(),
            }
            .into(),
        ))
    }

    fn guides(&self, list: NodeId) -> impl Iterator<Item = Guide> {
        let tree = self.tree;
        let nodes: Vec<NodeId> = tree.children_named(list, ns::DRAWING, "gd").collect();
        nodes.into_iter().filter_map(|node| {
            let formula = tree.attribute(node, "fmla")?;
            Some(Guide {
                name: tree.attribute(node, "name")?.into_owned(),
                formula: formula.split_whitespace().map(str::to_owned).collect(),
            })
        })
    }

    fn path(&self, node: NodeId) -> PathDefinition {
        let tree = self.tree;
        let steps = tree.elements(node).filter_map(|step| {
            let word = |name| tree.attribute(step, name).map(|word| word.into_owned());
            let points = tree.children_named(step, ns::DRAWING, "pt").flat_map(|pt| {
                ["x", "y"].map(|name| {
                    let place = tree.attribute(pt, name);
                    place.map_or_else(|| "0".to_owned(), |place| place.into_owned())
                })
            });
            let points: Vec<String> = points.collect();
            match tree.local_name(step) {
                "moveTo" => points.try_into().ok().map(Step::Move),
                "lnTo" => points.try_into().ok().map(Step::Line),
                "quadBezTo" => points.try_into().ok().map(Step::Quadratic),
                "cubicBezTo" => points.try_into().ok().map(Step::Cubic),
                "arcTo" => Some(Step::Arc([
                    word("wR")?,
                    word("hR")?,
                    word("stAng")?,
                    word("swAng")?,
                ])),
                "close" => Some(Step::Close),
                _ => None,
            }
        });
        PathDefinition {
            width: number(tree, node, "w"),
            height: number(tree, node, "h"),
            shade: tree
                .attribute(node, "fill")
                .map_or(Shade::Normal, |name| Shade::parse(&name)),
            is_stroked: flag(tree, node, "stroke") != Some(false),
            steps: steps.collect(),
        }
    }
}

fn flag(tree: &XmlTree, node: NodeId, name: &str) -> Option<bool> {
    let value = tree.attribute(node, name)?;
    Some(!matches!(value.as_ref(), "0" | "false" | "off"))
}

fn system(tree: &XmlTree, node: NodeId, name: &str) -> Option<[u8; 3]> {
    if let Some(last) = tree.attribute(node, "lastClr") {
        return parse_hex(&last);
    }
    Some(match name {
        "window" | "btnHighlight" | "highlightText" => [255, 255, 255],
        _ => [0, 0, 0],
    })
}

/// Цвет по имени из `prstClr`. Имена совпадают с CSS, но `dark`, `light` и
/// `medium` бывают сокращены.
fn named(name: &str) -> Option<[u8; 3]> {
    let shorten = |long: &str, short: &str| {
        let rest = name.strip_prefix(short)?;
        let next = rest.chars().next()?;
        next.is_uppercase().then(|| format!("{long}{rest}"))
    };
    let full = shorten("dark", "dk")
        .or_else(|| shorten("light", "lt"))
        .or_else(|| shorten("medium", "med"));
    let name = full.as_deref().unwrap_or(name).to_lowercase();
    let name = name.replace("grey", "gray");
    let found = NAMED.binary_search_by_key(&name.as_str(), |(known, _)| known);
    let [_, r, g, b] = NAMED.get(found.ok()?)?.1.to_be_bytes();
    Some([r, g, b])
}

const NAMED: [(&str, u32); 141] = [
    ("aliceblue", 0xF0F8FF),
    ("antiquewhite", 0xFAEBD7),
    ("aqua", 0x00FFFF),
    ("aquamarine", 0x7FFFD4),
    ("azure", 0xF0FFFF),
    ("beige", 0xF5F5DC),
    ("bisque", 0xFFE4C4),
    ("black", 0x000000),
    ("blanchedalmond", 0xFFEBCD),
    ("blue", 0x0000FF),
    ("blueviolet", 0x8A2BE2),
    ("brown", 0xA52A2A),
    ("burlywood", 0xDEB887),
    ("cadetblue", 0x5F9EA0),
    ("chartreuse", 0x7FFF00),
    ("chocolate", 0xD2691E),
    ("coral", 0xFF7F50),
    ("cornflowerblue", 0x6495ED),
    ("cornsilk", 0xFFF8DC),
    ("crimson", 0xDC143C),
    ("cyan", 0x00FFFF),
    ("darkblue", 0x00008B),
    ("darkcyan", 0x008B8B),
    ("darkgoldenrod", 0xB8860B),
    ("darkgray", 0xA9A9A9),
    ("darkgreen", 0x006400),
    ("darkkhaki", 0xBDB76B),
    ("darkmagenta", 0x8B008B),
    ("darkolivegreen", 0x556B2F),
    ("darkorange", 0xFF8C00),
    ("darkorchid", 0x9932CC),
    ("darkred", 0x8B0000),
    ("darksalmon", 0xE9967A),
    ("darkseagreen", 0x8FBC8F),
    ("darkslateblue", 0x483D8B),
    ("darkslategray", 0x2F4F4F),
    ("darkturquoise", 0x00CED1),
    ("darkviolet", 0x9400D3),
    ("deeppink", 0xFF1493),
    ("deepskyblue", 0x00BFFF),
    ("dimgray", 0x696969),
    ("dodgerblue", 0x1E90FF),
    ("firebrick", 0xB22222),
    ("floralwhite", 0xFFFAF0),
    ("forestgreen", 0x228B22),
    ("fuchsia", 0xFF00FF),
    ("gainsboro", 0xDCDCDC),
    ("ghostwhite", 0xF8F8FF),
    ("gold", 0xFFD700),
    ("goldenrod", 0xDAA520),
    ("gray", 0x808080),
    ("green", 0x008000),
    ("greenyellow", 0xADFF2F),
    ("honeydew", 0xF0FFF0),
    ("hotpink", 0xFF69B4),
    ("indianred", 0xCD5C5C),
    ("indigo", 0x4B0082),
    ("ivory", 0xFFFFF0),
    ("khaki", 0xF0E68C),
    ("lavender", 0xE6E6FA),
    ("lavenderblush", 0xFFF0F5),
    ("lawngreen", 0x7CFC00),
    ("lemonchiffon", 0xFFFACD),
    ("lightblue", 0xADD8E6),
    ("lightcoral", 0xF08080),
    ("lightcyan", 0xE0FFFF),
    ("lightgoldenrodyellow", 0xFAFAD2),
    ("lightgray", 0xD3D3D3),
    ("lightgreen", 0x90EE90),
    ("lightpink", 0xFFB6C1),
    ("lightsalmon", 0xFFA07A),
    ("lightseagreen", 0x20B2AA),
    ("lightskyblue", 0x87CEFA),
    ("lightslategray", 0x778899),
    ("lightsteelblue", 0xB0C4DE),
    ("lightyellow", 0xFFFFE0),
    ("lime", 0x00FF00),
    ("limegreen", 0x32CD32),
    ("linen", 0xFAF0E6),
    ("magenta", 0xFF00FF),
    ("maroon", 0x800000),
    ("mediumaquamarine", 0x66CDAA),
    ("mediumblue", 0x0000CD),
    ("mediumorchid", 0xBA55D3),
    ("mediumpurple", 0x9370DB),
    ("mediumseagreen", 0x3CB371),
    ("mediumslateblue", 0x7B68EE),
    ("mediumspringgreen", 0x00FA9A),
    ("mediumturquoise", 0x48D1CC),
    ("mediumvioletred", 0xC71585),
    ("midnightblue", 0x191970),
    ("mintcream", 0xF5FFFA),
    ("mistyrose", 0xFFE4E1),
    ("moccasin", 0xFFE4B5),
    ("navajowhite", 0xFFDEAD),
    ("navy", 0x000080),
    ("oldlace", 0xFDF5E6),
    ("olive", 0x808000),
    ("olivedrab", 0x6B8E23),
    ("orange", 0xFFA500),
    ("orangered", 0xFF4500),
    ("orchid", 0xDA70D6),
    ("palegoldenrod", 0xEEE8AA),
    ("palegreen", 0x98FB98),
    ("paleturquoise", 0xAFEEEE),
    ("palevioletred", 0xDB7093),
    ("papayawhip", 0xFFEFD5),
    ("peachpuff", 0xFFDAB9),
    ("peru", 0xCD853F),
    ("pink", 0xFFC0CB),
    ("plum", 0xDDA0DD),
    ("powderblue", 0xB0E0E6),
    ("purple", 0x800080),
    ("rebeccapurple", 0x663399),
    ("red", 0xFF0000),
    ("rosybrown", 0xBC8F8F),
    ("royalblue", 0x4169E1),
    ("saddlebrown", 0x8B4513),
    ("salmon", 0xFA8072),
    ("sandybrown", 0xF4A460),
    ("seagreen", 0x2E8B57),
    ("seashell", 0xFFF5EE),
    ("sienna", 0xA0522D),
    ("silver", 0xC0C0C0),
    ("skyblue", 0x87CEEB),
    ("slateblue", 0x6A5ACD),
    ("slategray", 0x708090),
    ("snow", 0xFFFAFA),
    ("springgreen", 0x00FF7F),
    ("steelblue", 0x4682B4),
    ("tan", 0xD2B48C),
    ("teal", 0x008080),
    ("thistle", 0xD8BFD8),
    ("tomato", 0xFF6347),
    ("turquoise", 0x40E0D0),
    ("violet", 0xEE82EE),
    ("wheat", 0xF5DEB3),
    ("white", 0xFFFFFF),
    ("whitesmoke", 0xF5F5F5),
    ("yellow", 0xFFFF00),
    ("yellowgreen", 0x9ACD32),
];

/// Цвет в записи DrawingML с префиксом `p`.
pub fn color_xml(color: &Color, p: &str) -> String {
    let (name, value) = match color.base {
        Base::Rgb([r, g, b]) => ("srgbClr", format!("{r:02X}{g:02X}{b:02X}")),
        Base::Theme(slot) => ("schemeClr", slot.name().to_owned()),
    };
    let changes: String = color
        .changes
        .iter()
        .map(|change| format!("<{p}{} val=\"{}\"/>", change.kind.name(), change.amount))
        .collect();
    match changes.is_empty() {
        true => format!("<{p}{name} val=\"{value}\"/>"),
        false => format!("<{p}{name} val=\"{value}\">{changes}</{p}{name}>"),
    }
}

/// Заливка в записи DrawingML. `embed` — отношение изображения.
pub fn fill_xml(fill: &Fill, p: &str, embed: &mut dyn FnMut(&str) -> Option<String>) -> String {
    match fill {
        Fill::None => format!("<{p}noFill/>"),
        Fill::Solid(color) => format!("<{p}solidFill>{}</{p}solidFill>", color_xml(color, p)),
        Fill::Gradient(gradient) => {
            let stops: String = gradient
                .stops
                .iter()
                .map(|stop| {
                    let color = color_xml(&stop.color, p);
                    format!("<{p}gs pos=\"{}\">{color}</{p}gs>", stop.at)
                })
                .collect();
            let path = |kind: &str, [l, t, r, b]: [i32; 4]| {
                format!(
                    "<{p}path path=\"{kind}\"><{p}fillToRect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/></{p}path>"
                )
            };
            let kind = match gradient.kind {
                GradientKind::Linear { angle, scaled } => {
                    let scaled = u8::from(scaled);
                    format!("<{p}lin ang=\"{angle}\" scaled=\"{scaled}\"/>")
                }
                GradientKind::Circle { focus } => path("circle", focus),
                GradientKind::Rectangle { focus } => path("rect", focus),
                GradientKind::Shape { focus } => path("shape", focus),
            };
            let turns = u8::from(gradient.turns);
            format!(
                "<{p}gradFill rotWithShape=\"{turns}\"><{p}gsLst>{stops}</{p}gsLst>{kind}</{p}gradFill>"
            )
        }
        Fill::Picture {
            resource,
            crop,
            is_tiled,
            tone,
        } => {
            let Some(id) = embed(resource) else {
                return format!("<{p}noFill/>");
            };
            let fade = tone_xml(tone, p);
            let mode = match is_tiled {
                true => format!(
                    "<{p}tile tx=\"0\" ty=\"0\" sx=\"100000\" sy=\"100000\" flip=\"none\" algn=\"tl\"/>"
                ),
                false => format!("<{p}stretch><{p}fillRect/></{p}stretch>"),
            };
            let rel = ns::REL;
            format!(
                "<{p}blipFill><{p}blip xmlns:r=\"{rel}\" r:embed=\"{id}\">{fade}</{p}blip>{}{mode}</{p}blipFill>",
                crop_xml(*crop, p)
            )
        }
        Fill::Pattern { name, front, back } => format!(
            "<{p}pattFill prst=\"{}\"><{p}fgClr>{}</{p}fgClr><{p}bgClr>{}</{p}bgClr></{p}pattFill>",
            ro_codecs::xml::escape_attribute(name),
            color_xml(front, p),
            color_xml(back, p)
        ),
    }
}

/// Поправки внутри `blip`.
pub fn tone_xml(tone: &Tone, p: &str) -> String {
    let mut output = String::new();
    if tone.opacity != 100_000 {
        output += &format!("<{p}alphaModFix amt=\"{}\"/>", tone.opacity);
    }
    if let Some(colors) = &tone.duotone {
        let [dark, light] = colors.each_ref().map(|color| color_xml(color, p));
        output += &format!("<{p}duotone>{dark}{light}</{p}duotone>");
    }
    output += &crate::picture::correction_xml(tone.correction, p);
    output
}

/// Обрезка изображения. Без неё — пустая строка.
pub fn crop_xml(crop: Crop, p: &str) -> String {
    if crop.is_empty() {
        return String::new();
    }
    let sides = [
        ("l", crop.left),
        ("t", crop.top),
        ("r", crop.right),
        ("b", crop.bottom),
    ];
    let sides: String = sides
        .iter()
        .filter(|(_, value)| *value != 0)
        .map(|(name, value)| format!(" {name}=\"{value}\""))
        .collect();
    format!("<{p}srcRect{sides}/>")
}

/// Линия в записи DrawingML. `name` — `ln`, `lnL` и другие.
pub fn line_xml(line: &Line, p: &str, name: &str) -> String {
    if line.is_none() {
        return format!("<{p}{name}><{p}noFill/></{p}{name}>");
    }
    let fill = fill_xml(&line.fill, p, &mut |_| None);
    let dash = match line.dash {
        Dash::Solid => String::new(),
        dash => format!("<{p}prstDash val=\"{}\"/>", dash.name()),
    };
    let size = |size: u8| ["sm", "med", "lg"][usize::from(size.min(2))];
    let arrow = |name: &str, arrow: Option<Arrow>| {
        arrow.map_or(String::new(), |arrow| {
            let kind = match arrow.kind {
                ArrowKind::Triangle => "triangle",
                ArrowKind::Stealth => "stealth",
                ArrowKind::Diamond => "diamond",
                ArrowKind::Oval => "oval",
                ArrowKind::Open => "arrow",
            };
            let (width, length) = (size(arrow.width), size(arrow.length));
            format!("<{p}{name} type=\"{kind}\" w=\"{width}\" len=\"{length}\"/>")
        })
    };
    let cap = if line.is_round { " cap=\"rnd\"" } else { "" };
    format!(
        "<{p}{name} w=\"{}\"{cap}>{fill}{dash}{}{}</{p}{name}>",
        line.width,
        arrow("headEnd", line.head),
        arrow("tailEnd", line.tail)
    )
}

/// Меняет линию, сохраняя вид соединений и незнакомые свойства.
pub fn change_line(
    tree: &XmlTree,
    node: NodeId,
    old: &Line,
    new: &Line,
    p: &str,
    patch: &mut Patch,
) {
    let mut children = Children::new(tree, node, LINE);
    if new.fill != old.fill {
        children.set(
            &["noFill", "solidFill", "gradFill", "pattFill"],
            fill_xml(&new.fill, p, &mut |_| None),
        );
    }
    if new.width != old.width {
        patch.set_attribute(tree, node, "w", Some(&new.width.to_string()));
    }
    if new.is_round != old.is_round {
        let cap = if new.is_round { "rnd" } else { "flat" };
        patch.set_attribute(tree, node, "cap", Some(cap));
    }
    if new.dash != old.dash {
        let xml = match new.dash {
            Dash::Solid => format!("<{p}prstDash val=\"solid\"/>"),
            dash => format!("<{p}prstDash val=\"{}\"/>", dash.name()),
        };
        children.set(&["prstDash", "custDash"], xml);
    }
    // Наконечники проще взять из полной записи линии.
    let part = |line: &Line, name: &str| {
        let whole = line_xml(line, p, "ln");
        let start = whole.find(&format!("<{p}{name} "))?;
        let end = whole[start..].find("/>")? + 2;
        Some(whole[start..start + end].to_owned())
    };
    let none = |name: &str| format!("<{p}{name} type=\"none\"/>");
    if new.head != old.head {
        let xml = part(new, "headEnd").unwrap_or_else(|| none("headEnd"));
        children.set(&["headEnd"], xml);
    }
    if new.tail != old.tail {
        let xml = part(new, "tailEnd").unwrap_or_else(|| none("tailEnd"));
        children.set(&["tailEnd"], xml);
    }
    children.write(patch);
}

/// Геометрия в записи DrawingML. Собственный контур копируется из источника,
/// поэтому здесь только готовые фигуры.
pub fn geometry_xml(geometry: &Geometry, p: &str) -> String {
    match geometry {
        Geometry::Preset { name, adjust } => {
            let adjust = adjust
                .iter()
                .map(|(name, value)| (name.as_str(), format!("val {value}")));
            let list = guides_xml("avLst", adjust, p);
            let name = word(name);
            format!("<{p}prstGeom prst=\"{name}\">{list}</{p}prstGeom>")
        }
        Geometry::Custom(own) => {
            let list = |tag: &str, all: &[Guide]| {
                let all = all
                    .iter()
                    .map(|guide| (guide.name.as_str(), guide.formula.join(" ")));
                guides_xml(tag, all, p)
            };
            let text = own.text.as_ref().map_or(String::new(), |sides| {
                let [l, t, r, b] = sides.each_ref().map(|side| word(side));
                format!("<{p}rect l=\"{l}\" t=\"{t}\" r=\"{r}\" b=\"{b}\"/>")
            });
            let paths: String = own.paths.iter().map(|path| path_xml(path, p)).collect();
            let (adjust, guides) = (list("avLst", &own.adjust), list("gdLst", &own.guides));
            format!(
                "<{p}custGeom>{adjust}{guides}<{p}ahLst/><{p}cxnLst/>{text}\
                 <{p}pathLst>{paths}</{p}pathLst></{p}custGeom>"
            )
        }
    }
}

fn word(text: &str) -> String {
    ro_codecs::xml::escape_attribute(text).to_string()
}

fn guides_xml<'a>(tag: &str, all: impl Iterator<Item = (&'a str, String)>, p: &str) -> String {
    let all: String = all
        .map(|(name, formula)| {
            let (name, formula) = (word(name), word(&formula));
            format!("<{p}gd name=\"{name}\" fmla=\"{formula}\"/>")
        })
        .collect();
    match all.is_empty() {
        true => format!("<{p}{tag}/>"),
        false => format!("<{p}{tag}>{all}</{p}{tag}>"),
    }
}

fn path_xml(path: &PathDefinition, p: &str) -> String {
    let points = |all: &[String]| -> String {
        let pairs = all.as_chunks::<2>().0.iter();
        pairs
            .map(|[x, y]| format!("<{p}pt x=\"{}\" y=\"{}\"/>", word(x), word(y)))
            .collect()
    };
    let step = |step: &Step| match step {
        Step::Move(to) => format!("<{p}moveTo>{}</{p}moveTo>", points(to)),
        Step::Line(to) => format!("<{p}lnTo>{}</{p}lnTo>", points(to)),
        Step::Quadratic(to) => format!("<{p}quadBezTo>{}</{p}quadBezTo>", points(to)),
        Step::Cubic(to) => format!("<{p}cubicBezTo>{}</{p}cubicBezTo>", points(to)),
        Step::Arc(parts) => {
            let [wide, high, start, swing] = parts.each_ref().map(|part| word(part));
            format!("<{p}arcTo wR=\"{wide}\" hR=\"{high}\" stAng=\"{start}\" swAng=\"{swing}\"/>")
        }
        Step::Close => format!("<{p}close/>"),
    };
    let side = |name: &str, value: Option<i64>| {
        value.map_or(String::new(), |value| format!(" {name}=\"{value}\""))
    };
    let shade = match path.shade {
        Shade::Normal => String::new(),
        shade => format!(" fill=\"{}\"", shade.name()),
    };
    let stroke = if path.is_stroked { "" } else { " stroke=\"0\"" };
    let steps: String = path.steps.iter().map(step).collect();
    let (width, height) = (side("w", path.width), side("h", path.height));
    format!("<{p}path{width}{height}{shade}{stroke}>{steps}</{p}path>")
}

/// Ближайший готовый штрих для записанного длинами. Длины — в тысячных
/// процента толщины линии.
fn own_dash(tree: &XmlTree, node: NodeId) -> Dash {
    let stops = tree.elements(node);
    let mut stops: Vec<i64> = stops.filter_map(|stop| number(tree, stop, "d")).collect();
    stops.dedup();
    let longest = stops.iter().max().copied().unwrap_or(0);
    let has_dots = stops.iter().any(|length| *length * 2 <= longest);
    match (longest, has_dots) {
        (..=0, _) => Dash::Solid,
        (..=150_000, _) => Dash::SystemDot,
        (..=350_000, false) => Dash::SystemDash,
        (..=350_000, true) => Dash::SystemDashDot,
        (..=500_000, false) => Dash::Dash,
        (..=500_000, true) => Dash::DashDot,
        (_, false) => Dash::LongDash,
        (_, true) => Dash::LongDashDot,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::effects::effects_xml;
    use ro_codecs::Limits;
    use ro_shapes::{Effects, Shadow};

    #[test]
    fn a_dash_given_by_lengths_takes_the_nearest_preset() {
        let dash = |stops: &[(u32, u32)]| {
            let stops = stops
                .iter()
                .map(|(d, sp)| format!("<a:ds d=\"{d}\" sp=\"{sp}\"/>"));
            let text = format!(
                "<a:custDash xmlns:a=\"{}\">{}</a:custDash>",
                ns::DRAWING,
                stops.collect::<String>()
            );
            let tree = XmlTree::parse("dash", text.as_bytes(), &Limits::default()).unwrap();
            own_dash(&tree, tree.root())
        };
        assert_eq!(dash(&[]), Dash::Solid);
        assert_eq!(dash(&[(100_000, 100_000)]), Dash::SystemDot);
        assert_eq!(dash(&[(299_000, 101_000)]), Dash::SystemDash);
        assert_eq!(dash(&[(600_000, 300_000)]), Dash::LongDash);
        let mixed = [(800_000, 300_000), (100_000, 300_000)];
        assert_eq!(dash(&mixed), Dash::LongDashDot);
    }

    #[test]
    fn look_survives_writing_and_reading() {
        let shade = Color::theme(Slot::Accent2).with(ColorChange::Shade, 50_000);
        let line = Line {
            fill: Fill::Solid(shade.clone()),
            width: 38_100,
            dash: Dash::LongDashDot,
            head: Some(Arrow::new(ArrowKind::Oval)),
            tail: Some(Arrow {
                kind: ArrowKind::Open,
                width: 2,
                length: 0,
            }),
            is_round: true,
        };
        let gradient = Fill::Gradient(Gradient {
            kind: GradientKind::Circle {
                focus: [50_000, 50_000, 50_000, 50_000],
            },
            stops: vec![
                Stop {
                    at: 0,
                    color: Color::rgb([1, 2, 3]),
                },
                Stop {
                    at: 100_000,
                    color: shade.with(ColorChange::Alpha, 30_000),
                },
            ],
            turns: false,
        });
        let shadow = Shadow {
            color: Color::rgb([0, 0, 0]).with(ColorChange::Alpha, 40_000),
            blur: 50_800,
            distance: 38_100,
            angle: 2_700_000,
            scale: (100_000, 100_000),
        };
        let effects = Effects {
            shadow: Some(shadow),
            ..Effects::default()
        };
        let shape = Geometry::Preset {
            name: "star5".into(),
            adjust: vec![("adj".into(), 20_000)],
        };
        let xml = format!(
            "<a:spPr xmlns:a=\"{}\">{}{}{}{}</a:spPr>",
            ns::DRAWING,
            geometry_xml(&shape, "a:"),
            fill_xml(&gradient, "a:", &mut |_| None),
            line_xml(&line, "a:", "ln"),
            effects_xml(&effects, &[], "a:"),
        );
        let tree = XmlTree::parse("t", xml.as_bytes(), &Limits::default()).unwrap();
        let context = Context::new(&tree, &|_| None);
        let root = tree.root();
        assert_eq!(context.geometry(root), Some(shape));
        assert_eq!(context.fill(root), Some(gradient));
        assert_eq!(context.effects(root), Some(effects));
        let node = tree.child(root, ns::DRAWING, "ln").unwrap();
        assert_eq!(context.line(node, &Line::default()), line);
    }

    #[test]
    fn own_outline_is_written_and_read_back() {
        let text = |words: &str| -> Vec<String> { words.split(' ').map(str::to_owned).collect() };
        let shape = Geometry::Custom(
            Definition {
                guides: vec![Guide {
                    name: "x1".into(),
                    formula: text("*/ w 1 2"),
                }],
                text: Some(["l", "t", "r", "b"].map(str::to_owned)),
                paths: vec![PathDefinition {
                    width: Some(100),
                    height: Some(50),
                    shade: Shade::DarkenLess,
                    is_stroked: false,
                    steps: vec![
                        Step::Move(text("0 0").try_into().unwrap()),
                        Step::Line(text("x1 50").try_into().unwrap()),
                        Step::Cubic(text("1 2 3 4 5 6").try_into().unwrap()),
                        Step::Arc(text("10 20 0 cd4").try_into().unwrap()),
                        Step::Close,
                    ],
                }],
                ..Definition::default()
            }
            .into(),
        );
        let own = geometry_xml(&shape, "a:");
        let xml = format!("<a:spPr xmlns:a=\"{}\">{own}</a:spPr>", ns::DRAWING);
        let tree = XmlTree::parse("t", xml.as_bytes(), &Limits::default()).unwrap();
        let context = Context::new(&tree, &|_| None);
        assert_eq!(context.geometry(tree.root()), Some(shape));
    }

    #[test]
    fn colors_are_found_by_short_names() {
        assert_eq!(named("dkOrange"), Some([255, 140, 0]));
        assert_eq!(named("ltGrey"), Some([0xD3, 0xD3, 0xD3]));
        assert_eq!(named("medSeaGreen"), Some([0x3C, 0xB3, 0x71]));
        assert_eq!(named("нет"), None);
        assert!(NAMED.is_sorted_by_key(|(name, _)| *name));
    }
}
