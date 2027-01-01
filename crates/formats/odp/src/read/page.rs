//! Образцы, слайды, заметки и примечания.

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::xml::NodeId;
use ro_comments::{CommentId, Remark, Signature, Thread};
use ro_i18n::Phrase;
use ro_odf::{Part, Props};
use ro_slides::shapes::{Backdrop, Fill};
use ro_slides::{
    Comment, HolderKey, Layout, LayoutId, Level, Own, Shape, ShapeKind, Slide, SlideId,
    TextParagraph, Transition,
};

use super::shape::Canvas;
use super::style::Cloth;
use super::{MAX_PAGES, Place, Reader};
use crate::{transition, units::emu};

/// Повторяющиеся надписи: колонтитулы и даты по имени.
#[derive(Default)]
pub(super) struct Declared(HashMap<(&'static str, String), String>);

const FIELDS: [(&str, &str, &str, &str); 3] = [
    (
        "dt",
        "presentation:date-time-decl",
        "presentation:use-date-time-name",
        "presentation:display-date-time",
    ),
    (
        "ftr",
        "presentation:footer-decl",
        "presentation:use-footer-name",
        "presentation:display-footer",
    ),
    ("sldNum", "", "", "presentation:display-page-number"),
];

impl Declared {
    pub fn read(part: &Part, show: NodeId) -> Self {
        let mut output = Self::default();
        for (kind, element, ..) in FIELDS.iter().filter(|(_, own, ..)| !own.is_empty()) {
            for node in part.children(show, element) {
                if let Some(name) = part.attribute(node, "presentation:name") {
                    output.0.insert((kind, name), part.text(node));
                }
            }
        }
        output
    }
}

impl<'a> Reader<'a> {
    /// Размер слайда — размер страницы первого показанного образца.
    pub(super) fn size(&mut self, common: Place<'_>, content: Place<'_>, first: Option<NodeId>) {
        let part = common.part;
        let wanted = first.and_then(|node| content.part.attribute(node, "draw:master-page-name"));
        let sections = part.children(part.root(), "office:master-styles");
        let pages: Vec<NodeId> = sections
            .flat_map(|node| part.children(node, "style:master-page"))
            .collect();
        let named = |node: &&NodeId| part.attribute(**node, "style:name") == wanted;
        let Some(page) = pages.iter().find(named).or(pages.first()) else {
            return;
        };
        let layout = part.attribute(*page, "style:page-layout-name");
        let layout = layout.unwrap_or_default();
        let look = self
            .file
            .styles
            .look(common.scope, "page-layout", Some(&layout));
        let side = |name: &str| look.get("page-layout", name).and_then(emu);
        if let (Some(width @ 1..), Some(height @ 1..)) =
            (side("fo:page-width"), side("fo:page-height"))
        {
            // Те же пределы, что и у PowerPoint.
            self.deck.width = width.clamp(914_400, 51_206_400);
            self.deck.height = height.clamp(914_400, 51_206_400);
        }
    }

    /// Каждый образец становится макетом.
    pub(super) fn masters(&mut self, common: Place<'a>) {
        let part = common.part;
        let sections = part.children(part.root(), "office:master-styles");
        let pages = sections.flat_map(|node| part.children(node, "style:master-page"));
        let pages: Vec<NodeId> = pages.take(MAX_PAGES).collect();
        let mut layouts = Vec::new();
        for (node, number) in pages.into_iter().zip(0..) {
            let name = part.attribute(node, "style:name").unwrap_or_default();
            let title = part.attribute(node, "style:display-name");
            let mut canvas = Canvas {
                place: common,
                bases: None,
                last: 1,
                tracks: Vec::new(),
                taken: Vec::new(),
            };
            let shapes = self.shapes(&mut canvas, node);
            // LibreOffice берёт фон образца из общего стиля, стиль страницы —
            // запасной.
            let styles = &self.file.styles;
            let own = format!("{name}-background");
            let mut own = styles.lineage(common.scope, "presentation", &own);
            let own = own.find_map(|style| {
                let props = style.groups.get("graphic")?;
                props.contains_key("draw:fill").then(|| props.clone())
            });
            let own = own.and_then(|props| self.backdrop(common, &props));
            let props = self.page_props(common, node);
            let background = own.or_else(|| self.backdrop(common, &props));
            let page = Slide {
                id: SlideId::of_layout(LayoutId(number)),
                shapes,
                layout: LayoutId(number),
                background,
                ..Slide::default()
            };
            let has = |family: &str| {
                let mut keys = page.shapes.iter().filter_map(|shape| shape.holder.as_ref());
                keys.any(|key| key.family() == family)
            };
            let mut layout = Layout {
                name: title.unwrap_or_else(|| name.clone()),
                kind: match (has("title"), has("body")) {
                    (true, true) => "obj",
                    (true, false) => "titleOnly",
                    _ => "blank",
                }
                .to_owned(),
                page,
                ..Layout::default()
            };
            layout.settle();
            self.layouts.insert(name, LayoutId(number));
            layouts.push(layout);
        }
        if !layouts.is_empty() {
            self.deck.layouts = Arc::new(layouts);
        }
    }

    fn page_props(&self, place: Place<'_>, node: NodeId) -> Props {
        let mut cloth = Cloth::default();
        let mut props = Props::new();
        if let Some(name) = place.part.attribute(node, "draw:style-name") {
            let styles = &self.file.styles;
            let lineage: Vec<_> = styles.lineage(place.scope, "drawing-page", &name).collect();
            for style in lineage.into_iter().rev() {
                cloth.lay(styles, style);
                props.extend(
                    style
                        .groups
                        .get("drawing-page")
                        .cloned()
                        .unwrap_or_default(),
                );
            }
        }
        props
    }

    fn backdrop(&mut self, place: Place<'_>, props: &Props) -> Option<Backdrop> {
        let fill = self.fill(place, props).filter(|fill| *fill != Fill::None)?;
        Some(Backdrop { fill })
    }

    pub(super) fn slide(
        &mut self,
        place: Place<'a>,
        node: NodeId,
        id: SlideId,
        declared: &Declared,
    ) -> Slide {
        let part = place.part;
        let master = part.attribute(node, "draw:master-page-name");
        let layout = master.and_then(|name| self.layouts.get(&name).copied());
        let layout = layout.unwrap_or_default();
        let page = self.deck.layouts.get(layout.0 as usize);
        let below: Vec<Shape> = page.map_or_else(Vec::new, |layout| layout.page.shapes.clone());
        let bases = below.iter().filter_map(|shape| {
            let levels: Vec<Level> = shape.body.levels.clone();
            Some((shape.holder.clone()?, levels))
        });
        let mut canvas = Canvas {
            place,
            bases: Some(bases.collect()),
            last: 1,
            tracks: Vec::new(),
            taken: Vec::new(),
        };
        let mut shapes = self.shapes(&mut canvas, node);
        let props = self.page_props(place, node);
        let is_shown = |name: &str| props.get(name).map(String::as_str) != Some("false");
        let shows_master = is_shown("presentation:background-objects-visible");
        if shows_master {
            let shown = fields((part, node), &props, declared, id);
            for (key, text) in shown {
                let known = below
                    .iter()
                    .find(|shape| shape.holder.as_ref() == Some(&key));
                if let Some(known) = known.filter(|_| !canvas.taken.contains(&key)) {
                    let is_number = key.kind.as_deref() == Some("sldNum");
                    let mut line = TextParagraph::plain(&text);
                    for run in &mut line.runs {
                        (run.is_number, run.locked) = (is_number, is_number);
                    }
                    shapes.push(Shape {
                        id: canvas.next(),
                        name: known.name.clone(),
                        kind: ShapeKind::Figure,
                        holder: Some(key),
                        own: Own::default(),
                        text: Some(vec![line]),
                        ..Shape::default()
                    });
                }
            }
        }
        let commands = super::timing::commands(part, node, &canvas.tracks);
        let effects = commands.unwrap_or_else(|| {
            if part.descendants(node).any(|own| match part.name(own) {
                ("anim", "par") => part.attribute(own, "presentation:preset-id").is_some(),
                ("anim", "seq" | "transitionFilter") => false,
                ("anim", _) => true,
                _ => false,
            }) {
                self.notice(Phrase::new(
                    "Анимация фигур не перенесена. Записи можно запустить по щелчку",
                    "Shape animation was not carried over. Recordings can be played on click",
                ));
            }
            canvas
                .tracks
                .iter()
                .map(|(_, id)| crate::recording::play(*id, 0, 1))
                .collect()
        });
        let background = match is_shown("presentation:background-visible") {
            true => self.backdrop(place, &props),
            // Скрытый фон образца открывает белую страницу.
            false => {
                let own = self.backdrop(place, &props);
                own.or_else(|| Some(Backdrop::solid([255; 3])))
            }
        };
        Slide {
            id,
            source: None,
            shapes,
            notes: notes(part, node),
            hidden: props.get("presentation:visibility").map(String::as_str) == Some("hidden"),
            layout,
            shows_master,
            background,
            map: None,
            effects,
            transition: change(&props, part, node),
            comments: self.comments(place, node),
        }
    }

    fn comments(&mut self, place: Place<'_>, node: NodeId) -> Vec<Comment> {
        let part = place.part;
        let known = self.deck.slides.iter().map(|slide| slide.comments.len());
        let first = known.sum::<usize>() + 1;
        let mut output = Vec::new();
        for own in part.children(node, "office:annotation") {
            let get = |name: &str| part.child(own, name).map(|node| part.text(node));
            let created = get("dc:date").unwrap_or_default();
            // Доли секунды Office не хранит.
            let created = created.split('.').next().unwrap_or_default().to_owned();
            let signature = Signature::new(&get("dc:creator").unwrap_or_default(), created);
            let text = lines(part, own);
            let length = |name: &str| part.attribute(own, name).as_deref().and_then(emu);
            let id = CommentId((first + output.len()) as u32);
            if let Ok(remark) = Remark::new(id, &signature, &text) {
                output.push(Comment {
                    thread: Thread::new(remark),
                    shape: None,
                    at: length("svg:x").zip(length("svg:y")),
                });
            }
        }
        output
    }
}

/// Колонтитулы, которые виден на слайде.
fn fields(
    (part, node): (&Part, NodeId),
    props: &Props,
    declared: &Declared,
    id: SlideId,
) -> Vec<(HolderKey, String)> {
    let shown = FIELDS.iter().zip([10, 11, 12]);
    let shown =
        shown.filter(|((.., flag), _)| props.get(*flag).map(String::as_str) == Some("true"));
    shown
        .filter_map(|((kind, _, using, _), index)| {
            let text = match *kind {
                "sldNum" => (id.0 - super::FIRST + 1).to_string(),
                _ => {
                    let name = part.attribute(node, using)?;
                    declared.0.get(&(*kind, name))?.trim().to_owned()
                }
            };
            let key = HolderKey {
                kind: Some((*kind).to_owned()),
                index: Some(index),
            };
            (!text.is_empty()).then_some((key, text))
        })
        .collect()
}

/// Простой текст абзацев внутри элемента, в том числе в списках.
fn lines(part: &Part, node: NodeId) -> String {
    let own = part
        .descendants(node)
        .filter(|own| matches!(part.name(*own), ("text", "p" | "h")));
    let own: Vec<String> = own
        .map(|own| {
            let mut text = String::new();
            for inner in part.descendants(own) {
                match part.name(inner) {
                    ("text", "tab") => text.push('\t'),
                    ("text", "line-break") => text.push('\n'),
                    ("text", "s") => {
                        let count = part.number(inner, "text:c").unwrap_or(1).clamp(1, 1000);
                        text += &" ".repeat(count as usize);
                    }
                    _ => {
                        let own = part.characters(inner).unwrap_or_default();
                        for symbol in own.chars() {
                            let is_space = symbol.is_ascii_whitespace();
                            if !(is_space && (text.is_empty() || text.ends_with([' ', '\n']))) {
                                text.push(if is_space { ' ' } else { symbol });
                            }
                        }
                    }
                }
            }
            text
        })
        .collect();
    own.join("\n")
}

fn notes(part: &Part, node: NodeId) -> String {
    let Some(page) = part.child(node, "presentation:notes") else {
        return String::new();
    };
    let mut frames = part.children(page, "draw:frame");
    let own =
        frames.find(|own| part.attribute(*own, "presentation:class").as_deref() == Some("notes"));
    let inner = own.and_then(|own| part.child(own, "draw:text-box"));
    inner.map_or_else(String::new, |inner| lines(part, inner))
}

/// Переход по свойствам страницы. `None` — обычная смена по щелчку.
fn change(props: &Props, part: &Part, page: NodeId) -> Option<Transition> {
    let get = |name: &str| props.get(name).map(String::as_str);
    let is_auto = get("presentation:transition-type") == Some("automatic");
    let after = get("presentation:duration").filter(|_| is_auto);
    let after = after.and_then(milliseconds);
    let kind = get("smil:type").map(|kind| {
        let subtype = get("smil:subtype").unwrap_or_default();
        transition::read(kind, subtype, get("smil:direction") == Some("reverse"))
    });
    if kind.is_none() && after.is_none() {
        return None;
    }
    let own = get("loext:transition-duration").or_else(|| get("smil:dur"));
    let duration = page_duration(part, page).or_else(|| own.and_then(milliseconds));
    let duration = duration.unwrap_or(match get("presentation:transition-speed") {
        Some("fast") => 500,
        Some("slow") => 2000,
        _ => 1000,
    });
    Some(Transition {
        kind,
        duration: duration.clamp(1, 600_000),
        on_click: !is_auto,
        after,
        steps: Vec::new(),
    })
}

/// Impress хранит точную длительность в шкале страницы, общий стиль
/// нескольких слайдов задаёт лишь приблизительную скорость. Эффекты
/// отдельных фигур и события других страниц не меняют переход.
fn page_duration(part: &Part, page: NodeId) -> Option<u32> {
    let id = part
        .attribute(page, "xml:id")
        .or_else(|| part.attribute(page, "draw:id"))?;
    let begin = format!("{id}.begin");
    let roots = part.children(page, "anim:par").filter(|root| {
        part.attribute(*root, "presentation:node-type").as_deref() == Some("timing-root")
    });
    let groups = roots.flat_map(|root| part.children(root, "anim:par"));
    let mut filters = groups
        .filter(|group| part.attribute(*group, "smil:begin").as_deref() == Some(&begin))
        .flat_map(|group| part.children(group, "anim:transitionFilter"))
        .filter(|node| part.attribute(*node, "smil:targetElement").is_none());
    let filter = filters.next()?;
    if filters.next().is_some() {
        return None;
    }
    milliseconds(&part.attribute(filter, "smil:dur")?)
}

/// Длительность `PT00H00M05S` или `1.5s`.
pub(super) fn milliseconds(text: &str) -> Option<u32> {
    let text = text.trim();
    let seconds = match text.strip_prefix("PT") {
        None => text.strip_suffix('s').unwrap_or(text).parse::<f64>().ok()?,
        Some(rest) => {
            let mut total = 0.0;
            let mut number = String::new();
            for symbol in rest.chars() {
                let size = match symbol {
                    'H' => 3600.0,
                    'M' => 60.0,
                    'S' => 1.0,
                    _ => {
                        number.push(if symbol == ',' { '.' } else { symbol });
                        continue;
                    }
                };
                total += number.parse::<f64>().ok()? * size;
                number.clear();
            }
            if rest.is_empty() || !number.is_empty() {
                return None;
            }
            total
        }
    };
    let is_sane = seconds.is_finite() && (0.0..=86_400.0).contains(&seconds);
    is_sane.then(|| (seconds * 1000.0).round() as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_read() {
        assert_eq!(milliseconds("PT00H01M05S"), Some(65_000));
        assert_eq!(milliseconds("PT1.5S"), Some(1500));
        assert_eq!(milliseconds("0.7s"), Some(700));
        assert_eq!(milliseconds("PTxS"), None);
        assert_eq!(milliseconds("PT"), None);
        assert_eq!(milliseconds("PT1Sx"), None);
        assert_eq!(milliseconds("1ss"), None);
    }
}
