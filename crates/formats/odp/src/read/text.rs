//! Текст фигур: абзацы, списки и оформление участков.

use ro_codecs::xml::NodeId;
use ro_odf::units::{color, percent, points};
use ro_odf::{Part, Props, Scope};
use ro_slides::shapes::Color;
use ro_slides::{
    Align, Bullet, Caps, Count, Digits, LINE_BREAK, Level, Link, Marker, MarkerSize, Spacing,
    TabStop, Tabs, TextParagraph, TextRun, TextStyle,
};

use super::style::Cloth;
use super::{Place, Reader};
use crate::units::emu;

/// Глубже настоящий текст не вкладывают.
const MAX_DEPTH: usize = 32;
/// Уровней списка в модели.
pub(super) const LEVELS: usize = 9;

/// Стиль списка: часть, в которой он лежит, и его узел.
pub(super) type ListAt = Option<(Scope, NodeId)>;

/// Оформление текста фигуры.
pub(super) struct Dress<'d> {
    /// Свойства фигуры для уровня текста.
    pub cloth: &'d dyn Fn(usize) -> Cloth,
    /// Список из стиля фигуры.
    pub list: ListAt,
    /// Уровни, которые абзац и так наследует.
    pub base: &'d [Level],
}

/// Место абзаца в списке.
#[derive(Clone, Copy)]
struct Item {
    list: ListAt,
    level: usize,
    has_marker: bool,
}

/// Маркер и отступы уровня списка.
#[derive(Default)]
struct Step {
    bullet: Option<Bullet>,
    marker: Marker,
    margin: i64,
    indent: i64,
}

/// Уровень без оформления: такой у надписей.
pub(super) fn plain() -> Level {
    Level {
        style: TextStyle {
            bold: Some(false),
            italic: Some(false),
            underline: Some(false),
            strike: Some(false),
            baseline: Some(0),
            caps: Some(Caps::None),
            ..TextStyle::default()
        },
        align: Some(Align::Start),
        bullet: Some(None),
        margin: Some(0),
        indent: Some(0),
        ..Level::default()
    }
}

#[derive(Default)]
struct Strand {
    runs: Vec<TextRun>,
    is_after_space: bool,
}

/// Оформление участка: стиль и ссылка.
#[derive(Clone, Default)]
struct Ink {
    cloth: Props,
    link: Option<Link>,
}

impl Strand {
    fn put(&mut self, text: &str, style: &TextStyle, link: Option<&Link>) {
        let last = self.runs.last_mut();
        let last =
            last.filter(|run| !run.locked && run.style == *style && run.link.as_ref() == link);
        match last {
            Some(run) => run.text.push_str(text),
            None => self.runs.push(TextRun {
                text: text.to_owned(),
                style: style.clone(),
                link: link.cloned(),
                ..TextRun::default()
            }),
        }
    }

    /// Подряд идущие пробелы в файле значат один.
    fn put_plain(&mut self, text: &str, style: &TextStyle, link: Option<&Link>) {
        let mut output = String::new();
        for symbol in text.chars() {
            let is_space = symbol.is_ascii_whitespace();
            if !(is_space && self.is_after_space) {
                output.push(if is_space { ' ' } else { symbol });
            }
            self.is_after_space = is_space;
        }
        if !output.is_empty() {
            self.put(&output, style, link);
        }
    }
}

impl Reader<'_> {
    /// Абзацы и списки внутри элемента.
    pub(super) fn paragraphs(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        dress: &Dress<'_>,
    ) -> Vec<TextParagraph> {
        let mut output = Vec::new();
        for child in place.part.elements(node) {
            match place.part.name(child) {
                ("text", "p" | "h") => {
                    output.push(self.paragraph(place, child, dress, None));
                }
                ("text", "list") => self.list(place, child, dress, (None, 0), &mut output),
                _ => {}
            }
        }
        output
    }

    fn list(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        dress: &Dress<'_>,
        (outer, depth): (ListAt, usize),
        output: &mut Vec<TextParagraph>,
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let part = place.part;
        let own = part.attribute(node, "text:style-name");
        let own = own.and_then(|name| self.list_style(place.scope, &name));
        let list = own.or(outer).or(dress.list);
        for item in part.elements(node) {
            let is_header = part.is(item, "text:list-header");
            if !is_header && !part.is(item, "text:list-item") {
                continue;
            }
            let mut own = Item {
                list,
                level: depth.min(LEVELS - 1),
                has_marker: !is_header,
            };
            for inner in part.elements(item) {
                match part.name(inner) {
                    ("text", "p" | "h") => {
                        output.push(self.paragraph(place, inner, dress, Some(own)));
                        own.has_marker = false;
                    }
                    ("text", "list") => self.list(place, inner, dress, (list, depth + 1), output),
                    _ => {}
                }
            }
        }
    }

    fn list_style(&self, scope: Scope, name: &str) -> ListAt {
        let found = self.file.styles.find(scope, "list-style", name)?;
        Some((found.scope, found.node))
    }

    fn paragraph(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        dress: &Dress<'_>,
        item: Option<Item>,
    ) -> TextParagraph {
        let part = place.part;
        let level = item.map_or(0, |item| item.level);
        let mut cloth = (dress.cloth)(level);
        let mut is_listed = item.is_some_and(|item| item.has_marker);
        if let Some(name) = part.attribute(node, "text:style-name") {
            let styles = &self.file.styles;
            cloth.dress(styles, place.scope, "paragraph", &name);
        }
        if cloth
            .paragraph
            .get("text:enable-numbering")
            .map(String::as_str)
            == Some("false")
        {
            is_listed = false;
        }
        let step = item.and_then(|item| {
            let (scope, node) = item.list?;
            self.step(scope, node, level)
        });
        let step = step.map(|step| match is_listed {
            true => step,
            // Абзац без маркера стоит под текстом пункта.
            false => Step {
                margin: step.margin,
                ..Step::default()
            },
        });
        let own = self.level(&cloth, step);
        let usual = plain();
        let base = dress.base.get(level).or(dress.base.last());
        let base = base.unwrap_or(&usual);
        let mut strand = Strand {
            is_after_space: true,
            ..Strand::default()
        };
        let ink = Ink {
            cloth: cloth.text,
            link: None,
        };
        self.inline(place, node, &ink, base, (&mut strand, 0));
        let mut output = thin(own, base);
        output.runs = strand.runs;
        output.level = level as u8;
        output
    }

    fn inline(
        &mut self,
        place: Place<'_>,
        node: NodeId,
        ink: &Ink,
        base: &Level,
        (strand, depth): (&mut Strand, usize),
    ) {
        if depth > MAX_DEPTH {
            return;
        }
        let part = place.part;
        let style = differing(&self.style(&ink.cloth), &base.style);
        let link = ink.link.as_ref();
        for child in part.nodes(node) {
            if let Some(text) = part.characters(child) {
                strand.put_plain(&text, &style, link);
                continue;
            }
            match part.name(child) {
                ("text", "s") => {
                    let count = part.number(child, "text:c").unwrap_or(1).clamp(1, 1000);
                    strand.put(&" ".repeat(count as usize), &style, link);
                    strand.is_after_space = true;
                }
                ("text", "tab") => strand.put("\t", &style, link),
                ("text", "line-break") => {
                    strand.put(&LINE_BREAK.to_string(), &style, link);
                    strand.is_after_space = true;
                }
                ("text", "page-number") => {
                    let shown = part.text(child);
                    let is_real = shown.trim().parse::<u32>().is_ok();
                    strand.runs.push(TextRun {
                        text: if is_real { shown.trim() } else { "‹#›" }.to_owned(),
                        style: style.clone(),
                        locked: true,
                        is_number: true,
                        ..TextRun::default()
                    });
                    strand.is_after_space = false;
                }
                ("text", "span") => {
                    let mut own = ink.clone();
                    if let Some(name) = part.attribute(child, "text:style-name") {
                        let mut cloth = Cloth {
                            text: own.cloth,
                            ..Cloth::default()
                        };
                        cloth.dress(&self.file.styles, place.scope, "text", &name);
                        own.cloth = cloth.text;
                    }
                    self.inline(place, child, &own, base, (strand, depth + 1));
                }
                ("text", "a") => {
                    let address = part.attribute(child, "xlink:href");
                    let mut own = ink.clone();
                    if let Some(link) = address.and_then(|address| self.link(&address)) {
                        own.link = Some(link);
                    }
                    self.inline(place, child, &own, base, (strand, depth + 1));
                }
                ("office", "annotation") | ("text", "note") => {}
                ("text" | "presentation", _) => {
                    self.inline(place, child, ink, base, (strand, depth + 1));
                }
                _ => {}
            }
        }
    }

    /// Ссылка по адресу. Чужие файлы и программы не связываются.
    pub(super) fn link(&mut self, address: &str) -> Option<Link> {
        if let Some(name) = address.strip_prefix('#') {
            let name = name.split('|').next().unwrap_or(name);
            return self.slides.get(name).copied().map(Link::Slide);
        }
        let known = ["http://", "https://", "mailto:", "ftp://", "tel:"];
        let start = address.to_ascii_lowercase();
        if known.iter().any(|known| start.starts_with(known)) {
            return Some(Link::Address(address.to_owned()));
        }
        self.notice(ro_i18n::Phrase::new(
            "Ссылки на файлы и программы не перенесены",
            "Links to files and programs were not carried over",
        ));
        None
    }

    /// Уровни заполнителя макета.
    pub(super) fn levels(&self, dress: &Dress<'_>, count: usize) -> Vec<Level> {
        let levels = 0..count.min(LEVELS);
        levels
            .map(|level| {
                let cloth = (dress.cloth)(level);
                let is_plain = cloth.paragraph.get("text:enable-numbering");
                let is_plain = is_plain.map(String::as_str) == Some("false");
                let step = dress.list.filter(|_| count > 1);
                let step = step.and_then(|(scope, node)| self.step(scope, node, level));
                let step = step.map(|step| match is_plain {
                    true => Step {
                        margin: step.margin,
                        ..Step::default()
                    },
                    false => step,
                });
                self.level(&cloth, step)
            })
            .collect()
    }

    /// Все свойства абзаца. Пустых не остаётся: умолчания Office другие.
    fn level(&self, cloth: &Cloth, step: Option<Step>) -> Level {
        let get = |name: &str| cloth.paragraph.get(name).map(String::as_str);
        let length = |name: &str| get(name).and_then(emu).unwrap_or(0);
        let step = step.unwrap_or_default();
        let gap = |name: &str| {
            let size = get(name).and_then(points).unwrap_or(0.0) * 100.0;
            Some(Spacing::Exact(size.clamp(0.0, 158_400.0).round() as u32))
        };
        let height = |text: &str| match percent(text) {
            Some(share) => Some(Spacing::Percent(
                (share * 1000.0).clamp(1000.0, 1_000_000.0).round() as u32,
            )),
            None => {
                let size = points(text)? * 100.0;
                Some(Spacing::Exact(size.clamp(0.0, 158_400.0).round() as u32))
            }
        };
        let line = get("fo:line-height").and_then(height);
        let most = 51_206_400;
        let margin = (step.margin + length("fo:margin-left")).clamp(0, most);
        let stops = cloth.stops.iter().flatten().map(|stop| TabStop {
            // Позиция отсчитывается от отступа, а у PowerPoint — от края.
            at: stop.at.saturating_add(margin),
            ..*stop
        });
        Level {
            style: self.style(&cloth.text),
            align: Some(match get("fo:text-align") {
                Some("center") => Align::Center,
                Some("end" | "right") => Align::End,
                Some("justify") => Align::Justify,
                _ => Align::Start,
            }),
            bullet: Some(step.bullet),
            marker: step.marker,
            margin: Some(margin),
            indent: Some((step.indent + length("fo:text-indent")).clamp(-most, most)),
            line: line.or(Some(Spacing::Percent(100_000))),
            before: gap("fo:margin-top"),
            after: gap("fo:margin-bottom"),
            tabs: Tabs {
                step: get("style:tab-stop-distance").and_then(emu),
                stops: Some(stops.collect()),
            },
        }
    }

    fn style(&self, props: &Props) -> TextStyle {
        let get = |name: &str| props.get(name).map(String::as_str);
        let is_on = |name: &str| Some(get(name).is_some_and(|own| own != "none"));
        let weight = get("fo:font-weight").unwrap_or("normal");
        let size = get("fo:font-size").and_then(points).unwrap_or(18.0) * 100.0;
        let place = get("style:text-position").unwrap_or("0%");
        let place = match place.split_whitespace().next() {
            Some("super") => 30_000,
            Some("sub") => -25_000,
            Some(share) => percent(share).map_or(0, |share| (share * 1000.0) as i32),
            None => 0,
        };
        let is_auto = get("style:use-window-font-color") == Some("true");
        let own = get("fo:color").and_then(color).filter(|_| !is_auto);
        TextStyle {
            bold: Some(weight == "bold" || weight.parse::<u32>().is_ok_and(|own| own >= 600)),
            italic: Some(matches!(get("fo:font-style"), Some("italic" | "oblique"))),
            underline: is_on("style:text-underline-style"),
            centipoints: Some(size.clamp(100.0, 400_000.0).round() as u32),
            strike: is_on("style:text-line-through-style"),
            baseline: Some(place.clamp(-100_000, 100_000)),
            color: Some(Color::rgb(own.unwrap_or_default())),
            font: self.file.styles.font(props).filter(|name| !name.is_empty()),
            caps: Some(match (get("fo:text-transform"), get("fo:font-variant")) {
                (Some("uppercase"), _) => Caps::All,
                (_, Some("small-caps")) => Caps::Small,
                _ => Caps::None,
            }),
        }
    }

    /// Уровень списка по его описанию.
    fn step(&self, scope: Scope, node: NodeId, level: usize) -> Option<Step> {
        let part = self.file.styles.part(scope);
        let wanted = level as i64 + 1;
        let mut known = part.elements(node);
        let own = known.find(|own| part.number(*own, "text:level") == Some(wanted))?;
        let place = part.child(own, "style:list-level-properties");
        let get = |node: Option<NodeId>, name: &str| part.attribute(node?, name);
        let length = |node, name: &str| {
            let text = get(node, name);
            text.as_deref().and_then(emu).unwrap_or(0)
        };
        let aligned = place.and_then(|place| part.child(place, "style:list-level-label-alignment"));
        let (margin, indent) = match aligned {
            Some(_) => (
                length(aligned, "fo:margin-left"),
                length(aligned, "fo:text-indent"),
            ),
            None => {
                let label = length(place, "text:min-label-width");
                (length(place, "text:space-before") + label, -label)
            }
        };
        let text = part.child(own, "style:text-properties");
        let mut bullet = match part.name(own).1 {
            "list-level-style-bullet" => {
                let symbol = part.attribute(own, "text:bullet-char");
                symbol
                    .filter(|own| !own.is_empty())
                    .map(|own| Bullet::Text(own.chars().take(4).collect()))
            }
            "list-level-style-number" => number(part, own),
            "list-level-style-image" => Some(Bullet::Text("•".to_owned())),
            _ => None,
        };
        let marker = match &bullet {
            None => Marker::default(),
            Some(bullet) => self.marker(part, text, bullet),
        };
        if let Some(Bullet::Text(own)) = &mut bullet {
            let font = marker.font.as_ref().and_then(Option::as_deref);
            let known = own.chars().map(|own| crate::symbol::letter(font, own));
            *own = known.collect();
        }
        Some(Step {
            bullet,
            marker,
            margin,
            indent,
        })
    }

    fn marker(&self, part: &Part, node: Option<NodeId>, bullet: &Bullet) -> Marker {
        let props: Props = match node {
            Some(node) => part.attributes(node).collect(),
            None => Props::new(),
        };
        let get = |name: &str| props.get(name).map(String::as_str);
        let is_auto = get("style:use-window-font-color") == Some("true");
        let own = get("fo:color").and_then(color).filter(|_| !is_auto);
        let size = get("fo:font-size").and_then(percent);
        let size = size.filter(|size| (size - 100.0).abs() > 0.5);
        let size = size.map(|size| (size.clamp(25.0, 400.0) * 1000.0).round() as u32);
        // Номер набирается шрифтом текста.
        let is_symbol = matches!(bullet, Bullet::Text(_));
        let font = self
            .file
            .styles
            .font(&props)
            .filter(|name| !name.is_empty());
        Marker {
            color: Some(own.map(Color::rgb)),
            size: Some(size.map(MarkerSize::Percent)),
            font: Some(font.filter(|_| is_symbol)),
        }
    }
}

fn number(part: &Part, node: NodeId) -> Option<Bullet> {
    let format = part.attribute(node, "style:num-format")?;
    if format.is_empty() {
        return None;
    }
    let side = |name: &str| part.attribute(node, name).unwrap_or_default();
    let sample = match (
        side("style:num-prefix").trim(),
        side("style:num-suffix").trim(),
    ) {
        ("(", ")") => "(%)",
        (_, ")") => "%)",
        (_, ".") => "%.",
        _ => "%",
    };
    let start = part.attribute(node, "text:start-value");
    Some(Bullet::Number(Count {
        sample: sample.to_owned(),
        digits: match format.as_str() {
            "a" => Digits::SmallLetters,
            "A" => Digits::Letters,
            "i" => Digits::SmallRoman,
            "I" => Digits::Roman,
            _ => Digits::Arabic,
        },
        start: start.and_then(|own| own.parse().ok()).unwrap_or(1),
    }))
}

/// Свойства, которых нет у уровня.
fn differing(own: &TextStyle, base: &TextStyle) -> TextStyle {
    fn left<T: PartialEq + Clone>(own: &Option<T>, base: &Option<T>) -> Option<T> {
        own.clone().filter(|_| own != base)
    }
    TextStyle {
        bold: left(&own.bold, &base.bold),
        italic: left(&own.italic, &base.italic),
        underline: left(&own.underline, &base.underline),
        centipoints: left(&own.centipoints, &base.centipoints),
        strike: left(&own.strike, &base.strike),
        baseline: left(&own.baseline, &base.baseline),
        color: left(&own.color, &base.color),
        font: left(&own.font, &base.font),
        caps: left(&own.caps, &base.caps),
    }
}

/// Абзац с тем, чего нет у уровня.
fn thin(own: Level, base: &Level) -> TextParagraph {
    fn left<T: PartialEq>(own: Option<T>, base: &Option<T>) -> Option<T> {
        match own == *base {
            true => None,
            false => own,
        }
    }
    TextParagraph {
        align: left(own.align, &base.align),
        bullet: left(own.bullet, &base.bullet),
        marker: Marker {
            color: left(own.marker.color, &base.marker.color),
            size: left(own.marker.size, &base.marker.size),
            font: left(own.marker.font, &base.marker.font),
        },
        line: left(own.line, &base.line),
        before: left(own.before, &base.before),
        after: left(own.after, &base.after),
        margin: left(own.margin, &base.margin),
        indent: left(own.indent, &base.indent),
        tabs: Tabs {
            step: left(own.tabs.step, &base.tabs.step),
            stops: left(own.tabs.stops, &base.tabs.stops),
        },
        ..TextParagraph::default()
    }
}
