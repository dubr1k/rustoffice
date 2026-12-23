//! Фигуры и надписи Word: `wps:wsp`, группы `wpg:wgp` и схемы SmartArt вместе с
//! их текстом.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::diagram::Ids;
use ro_drawing::figure::{Reader, piece};
use ro_drawing::look::Context;
use ro_opc::ns;
use ro_writer::figures::{Art, BREAK, Paragraph, Run, Side, Style};
use ro_writer::shapes::Color;
use ro_writer::{Alignment, EmbeddedShape, TextFormat};

use super::attribute;
use super::inline::{COMPATIBILITY, WORD_DRAWING, node_text};
use super::links::Links;
use super::properties::{alignment, text_format};
use super::styles::{Styles, Theme};

/// Кегль текста без своего размера: 10 пунктов, как в Word.
const TEXT_SIZE: u32 = 1000;

pub(crate) struct Shapes<'a> {
    pub tree: &'a XmlTree,
    pub links: &'a Links,
    pub theme: &'a Theme,
    pub styles: &'a Styles,
}

/// Рисунок из участка: сам `w:drawing` или новая запись из пары вариантов.
pub(crate) fn drawing(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    if tree.is(node, ns::WORD, "drawing") {
        return Some(node);
    }
    let choice = tree.child(node, COMPATIBILITY, "Choice")?;
    tree.child(choice, ns::WORD, "drawing")
}

/// Фигура или группа внутри `w:drawing`.
pub(crate) fn drawn(tree: &XmlTree, drawing: NodeId) -> Option<NodeId> {
    let holder = tree.elements(drawing).next()?;
    let data = tree.path(holder, ns::DRAWING, &["graphic", "graphicData"])?;
    let mut parts = tree.elements(data);
    parts.find(|node| matches!(tree.local_name(*node), "wsp" | "wgp"))
}

/// Рамка рисунка в EMU.
pub(crate) fn extent(tree: &XmlTree, drawing: NodeId) -> Option<(i64, i64)> {
    let holder = tree.elements(drawing).next()?;
    let own = tree.child(holder, WORD_DRAWING, "extent")?;
    let side = |name| tree.attribute(own, name)?.trim().parse::<i64>().ok();
    Some((side("cx")?, side("cy")?))
}

/// Содержимое надписи.
pub(crate) fn words(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    tree.child(piece(tree, node, "txbx")?, ns::WORD, "txbxContent")
}

/// Абзацы надписи, в том числе внутри таблиц и элементов управления.
pub(crate) fn paragraphs(tree: &XmlTree, node: NodeId) -> Vec<NodeId> {
    let mut output = Vec::new();
    let mut rest: Vec<NodeId> = vec![node];
    while let Some(node) = rest.pop() {
        if tree.is(node, ns::WORD, "p") {
            output.push(node);
            continue;
        }
        let start = rest.len();
        rest.extend(tree.elements(node));
        rest[start..].reverse();
    }
    output
}

/// Участки абзаца с их текстом. Удалённый исправлением текст не считается.
pub(crate) fn runs(tree: &XmlTree, node: NodeId) -> Vec<(NodeId, String)> {
    let mut output = Vec::new();
    let mut rest = vec![node];
    while let Some(node) = rest.pop() {
        if tree.is(node, ns::WORD, "r") {
            let text: String = tree
                .elements(node)
                .filter_map(|part| symbols(tree, part))
                .collect();
            if !text.is_empty() {
                output.push((node, text));
            }
            continue;
        }
        let start = rest.len();
        let is_seen = |node: &NodeId| !matches!(tree.local_name(*node), "del" | "moveFrom" | "pPr");
        rest.extend(tree.elements(node).filter(is_seen));
        rest[start..].reverse();
    }
    output
}

/// Текст части участка. `None` — часть без текста или незнакомая.
fn symbols(tree: &XmlTree, node: NodeId) -> Option<String> {
    if tree.namespace(node) != ns::WORD {
        return None;
    }
    Some(match tree.local_name(node) {
        "t" => node_text(tree, node),
        "tab" => "\t".to_owned(),
        "noBreakHyphen" => "\u{2011}".to_owned(),
        "cr" => BREAK.to_string(),
        "br" if is_line_break(tree, node) => BREAK.to_string(),
        _ => return None,
    })
}

fn is_line_break(tree: &XmlTree, node: NodeId) -> bool {
    matches!(
        attribute(tree, node, "type").as_deref(),
        None | Some("textWrapping")
    )
}

/// Можно ли заменить текст, ничего не потеряв.
fn is_plain(tree: &XmlTree, content: NodeId) -> bool {
    tree.elements(content).all(|paragraph| {
        tree.is(paragraph, ns::WORD, "p")
            && tree
                .elements(paragraph)
                .all(|part| match tree.local_name(part) {
                    "pPr" | "proofErr" => true,
                    "r" => tree.elements(part).all(|own| {
                        matches!(tree.local_name(own), "rPr" | "lastRenderedPageBreak")
                            || symbols(tree, own).is_some()
                    }),
                    _ => false,
                })
    })
}

impl Shapes<'_> {
    /// `None` — внутри не фигура, она скрыта или показать её нечем.
    pub fn read(&self, drawing: NodeId) -> Option<EmbeddedShape> {
        let tree = self.tree;
        let holder = tree.elements(drawing).next()?;
        let naming = tree.child(holder, WORD_DRAWING, "docPr")?;
        let hidden = tree.attribute(naming, "hidden");
        if hidden.is_some_and(|value| super::is_on(Some(&value))) {
            return None;
        }
        let Some(node) = drawn(tree, drawing) else {
            let ids = Ids::of(tree, drawing)?;
            let styles = &self.theme.drawing;
            let own = self
                .links
                .diagrams
                .read(&ids, styles, extent(tree, drawing))?;
            return Some(EmbeddedShape {
                art: own.into(),
                is_locked: false,
            });
        };
        let resource = |id: &str| self.links.target(id).map(str::to_owned);
        let words = |node: NodeId, color: Option<&Color>| self.words(node, color);
        let reader = Reader {
            context: Context::new(tree, &resource),
            styles: &self.theme.drawing,
            size: TEXT_SIZE,
            words: Some(&words),
        };
        let art = reader.art(node)?;
        let content = self::words(tree, node);
        Some(EmbeddedShape {
            is_locked: match art {
                Art::Group(_) | Art::Diagram(_) => true,
                Art::Figure(_) => content.is_some_and(|own| !is_plain(tree, own)),
            },
            art,
        })
    }

    fn words(&self, node: NodeId, color: Option<&Color>) -> Vec<Paragraph> {
        let nodes = paragraphs(self.tree, node).into_iter();
        nodes.map(|node| self.paragraph(node, color)).collect()
    }

    fn paragraph(&self, node: NodeId, color: Option<&Color>) -> Paragraph {
        let tree = self.tree;
        let own = tree.child(node, ns::WORD, "pPr");
        let named = |id: &str| self.styles.styles.iter().find(|style| style.id == id);
        let id = own.and_then(|own| super::child_value(tree, own, "pStyle"));
        let style = id.as_deref().and_then(named);
        let style = style.or_else(|| named(self.styles.default.as_deref()?));
        let base = style.map_or(&self.styles.base.text, |style| &style.text);
        let look = |properties: Option<NodeId>| {
            let direct = text_format(tree, properties, self.theme);
            let inner = direct.style.as_deref().and_then(named);
            let base = inner.map_or_else(|| base.clone(), |inner| inner.text.over(base));
            self.style(&direct.over(&base), color)
        };
        let side = own.and_then(|own| alignment(tree, own));
        let side = side.or_else(|| {
            let base = style.map_or(&self.styles.base.paragraph, |style| &style.paragraph);
            base.alignment
        });
        let runs = runs(tree, node).into_iter().map(|(node, text)| Run {
            text,
            style: look(tree.child(node, ns::WORD, "rPr")),
        });
        let mark = own.and_then(|own| tree.child(own, ns::WORD, "rPr"));
        Paragraph::new(self::side(side), runs.collect(), look(mark))
    }

    /// Цвета сразу переводятся в точные: Word хранит их у букв так же.
    fn style(&self, format: &TextFormat, color: Option<&Color>) -> Style {
        let own = format.color.map(Color::rgb);
        let shared = color.map(|color| Color::rgb(color.opaque(&self.theme.shapes)));
        Style {
            size: format
                .half_points
                .map_or(TEXT_SIZE, |size| u32::from(size) * 50),
            bold: format.bold == Some(true),
            italic: format.italic == Some(true),
            underline: format.underline == Some(true),
            strike: format.strike == Some(true),
            color: own.or(shared),
            font: format.font.clone(),
        }
    }
}

fn side(alignment: Option<Alignment>) -> Side {
    match alignment {
        Some(Alignment::Center) => Side::Center,
        Some(Alignment::End) => Side::End,
        Some(Alignment::Justify) => Side::Justify,
        _ => Side::Start,
    }
}
