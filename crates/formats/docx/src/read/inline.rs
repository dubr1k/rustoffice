//! Содержимое абзаца: текст, объекты и соответствие участкам XML.

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::xml::{Attribute, NodeId, XmlTree};
use ro_drawing::diagram::Ids;
use ro_drawing::figure::piece;
use ro_math_format::omml;
use ro_opc::ns;
use ro_writer::{
    Alignment, CommentId, Fragment, InlineObject, Link, OBJECT, ObjectKind, ParagraphId,
    RevisionKind, RevisionMark, TextFormat,
};

use super::attribute;
use super::fields::{self, Edge};
use super::links::Links;
use super::properties::text_format;
use super::shapes::{self, Shapes};
use super::styles::{Styles, Theme};
use crate::comments::ranges::Ranges;
use crate::source::{Piece, PieceKind, SourceObject, SourceRun};
use crate::spans::Spans;

pub(crate) const COMPATIBILITY: &str =
    "http://schemas.openxmlformats.org/markup-compatibility/2006";
pub(crate) const WORD_DRAWING: &str =
    "http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing";
/// Английских метрических единиц в пункте.
pub(crate) const EMU: f32 = 12_700.0;

pub(crate) struct InlineReader<'a> {
    tree: &'a XmlTree,
    relations: &'a Links,
    theme: &'a Theme,
    styles: &'a Styles,
    objects: Vec<SourceObject>,
    links: Vec<NodeId>,
    revisions: Vec<(String, NodeId)>,
    pub comments: Ranges,
    bookmarks: Spans<Arc<str>>,
    controls: crate::controls::Controls,
    edges: HashMap<NodeId, Edge>,
}

/// Охват, в котором находится читаемый участок.
#[derive(Clone, Default)]
struct Context {
    wrappers: Vec<NodeId>,
    revision: Option<RevisionMark>,
    link: Option<Link>,
}

struct Line {
    content: Fragment,
    runs: Vec<SourceRun>,
}

/// Что собрано при чтении абзацев.
pub(crate) struct Finished {
    pub objects: Vec<SourceObject>,
    pub links: Vec<NodeId>,
    pub revisions: Vec<(String, NodeId)>,
    pub comments: HashMap<CommentId, ParagraphId>,
}

impl<'a> InlineReader<'a> {
    pub fn new(
        tree: &'a XmlTree,
        (relations, theme, styles): (&'a Links, &'a Theme, &'a Styles),
        comments: Ranges,
    ) -> Self {
        Self {
            tree,
            relations,
            theme,
            styles,
            objects: Vec::new(),
            links: Vec::new(),
            revisions: Vec::new(),
            comments,
            bookmarks: crate::bookmarks::spans(tree),
            controls: crate::controls::Controls::read(tree),
            edges: fields::edges(tree),
        }
    }

    pub fn finish(self) -> Finished {
        Finished {
            objects: self.objects,
            links: self.links,
            revisions: self.revisions,
            comments: self.comments.places,
        }
    }

    pub fn paragraph(&mut self, node: NodeId) -> (Fragment, Vec<SourceRun>) {
        let mut line = Line {
            content: Fragment::default(),
            runs: Vec::new(),
        };
        self.walk(node, &Context::default(), &mut line);
        (line.content, line.runs)
    }

    fn walk(&mut self, parent: NodeId, context: &Context, line: &mut Line) {
        let tree = self.tree;
        let nodes: Vec<NodeId> = tree.elements(parent).collect();
        let mut at = 0;
        while at < nodes.len() {
            let node = nodes[at];
            at += 1;
            if tree.namespace(node) == ns::MATH {
                let name = tree.local_name(node);
                if name == "oMath" || name == "oMathPara" {
                    let mut object = match omml::read(tree, node) {
                        Some(equation) => InlineObject::math(equation),
                        None => InlineObject::new(ObjectKind::Math, tree.text(node)),
                    };
                    object.block = omml::alignment(tree, node).map(|side| match side {
                        omml::Side::Start => Alignment::Start,
                        omml::Side::Center => Alignment::Center,
                        omml::Side::End => Alignment::End,
                    });
                    self.whole(&[node], object, context, line);
                }
                continue;
            }
            if tree.namespace(node) == COMPATIBILITY {
                let object = InlineObject::new(ObjectKind::Opaque, "");
                self.whole(&[node], object, context, line);
                continue;
            }
            if tree.namespace(node) != ns::WORD {
                continue;
            }
            match tree.local_name(node) {
                "r" => {
                    let length = fields::complete_field(tree, &nodes[at - 1..]);
                    if let Some(edge) = self.edges.get(&node) {
                        let object = InlineObject::field_edge(&edge.code, edge.part);
                        let last = nodes[at - 1..].iter().position(|own| *own == edge.last);
                        let length = last.map_or(1, |last| last + 1);
                        self.whole(&nodes[at - 1..at - 1 + length], object, context, line);
                        at += length - 1;
                    } else if length > 0 {
                        let field = &nodes[at - 1..at - 1 + length];
                        let code = fields::field_code(tree, field);
                        let label = fields::field_result(tree, field);
                        let object = fields::object(tree, field, &code, label);
                        self.whole(field, object, context, line);
                        at += length - 1;
                    } else {
                        self.run(node, context, line);
                    }
                }
                "fldSimple" => {
                    let label = texts(tree, node);
                    let code = attribute(tree, node, "instr").unwrap_or_default();
                    let object = fields::object(tree, &[node], &code, label);
                    self.whole(&[node], object, context, line);
                }
                "hyperlink" => self.hyperlink(node, context, line),
                "ins" | "moveTo" => self.revision(node, RevisionKind::Inserted, context, line),
                "del" | "moveFrom" => self.revision(node, RevisionKind::Deleted, context, line),
                "sdt" => {
                    if let Some(content) = tree.child(node, ns::WORD, "sdtContent") {
                        // Элемент управления закрывает внешние охваты от правки.
                        let inner = Context {
                            wrappers: Vec::new(),
                            ..context.clone()
                        };
                        self.walk(content, &inner, line);
                    }
                }
                "smartTag" | "customXml" | "dir" | "bdo" => {
                    let inner = Context {
                        wrappers: Vec::new(),
                        ..context.clone()
                    };
                    self.walk(node, &inner, line);
                }
                _ => {}
            }
        }
    }

    fn hyperlink(&mut self, node: NodeId, context: &Context, line: &mut Line) {
        let tree = self.tree;
        let address = tree
            .attribute_ns(node, ns::REL, "id")
            .and_then(|id| {
                self.relations
                    .relationships
                    .iter()
                    .find(|known| known.id == id)
            })
            .map(|relationship| relationship.target.clone());
        let anchor = attribute(tree, node, "anchor").map(|anchor| format!("#{anchor}"));
        let target = match (address, anchor) {
            (Some(address), Some(anchor)) => address + &anchor,
            (address, anchor) => address.or(anchor).unwrap_or_default(),
        };
        let mut inner = context.clone();
        inner.wrappers.push(node);
        inner.link = Some(Link {
            target,
            origin: Some(self.links.len() as u32),
        });
        self.links.push(node);
        self.walk(node, &inner, line);
    }

    fn revision(&mut self, node: NodeId, kind: RevisionKind, context: &Context, line: &mut Line) {
        let tree = self.tree;
        let author = attribute(tree, node, "author").unwrap_or_default();
        let base = attribute(tree, node, "id").unwrap_or_default();
        // Повтор идентификатора не должен объединять разные исправления.
        let mut id = base.clone();
        let mut number = 1;
        while self.revisions.iter().any(|(known, _)| *known == id) {
            number += 1;
            id = format!("{base}/{number}");
        }
        self.revisions.push((id.clone(), node));
        let mut inner = context.clone();
        inner.wrappers.push(node);
        // Чужую вставку удаляют внутри неё самой.
        let is_over = |mark: &RevisionMark| {
            kind == RevisionKind::Deleted && mark.kind == RevisionKind::Inserted
        };
        inner.revision = Some(RevisionMark {
            id,
            kind,
            author,
            created: attribute(tree, node, "date").unwrap_or_default(),
            beneath: context.revision.clone().filter(is_over).map(Box::new),
        });
        self.walk(node, &inner, line);
    }

    /// Добавляет неделимый объект из одного или нескольких соседних узлов.
    fn whole(
        &mut self,
        nodes: &[NodeId],
        mut object: InlineObject,
        context: &Context,
        line: &mut Line,
    ) {
        let tree = self.tree;
        let (Some(first), Some(last)) = (nodes.first(), nodes.last()) else {
            return;
        };
        let span = tree.span(*first).start..tree.span(*last).end;
        // Оформление поля видно по его результату, то есть по последнему тексту.
        let properties = nodes
            .iter()
            .rev()
            .flat_map(|node| std::iter::once(*node).chain(tree.descendants(*node)))
            .find(|node| {
                tree.is(*node, ns::WORD, "r")
                    && ["t", "delText"]
                        .iter()
                        .any(|name| tree.child(*node, ns::WORD, name).is_some())
            })
            .and_then(|run| tree.child(run, ns::WORD, "rPr"));
        let format = self.format(properties, context, span.start);
        object.origin = Some(self.objects.len() as u32);
        self.objects.push(SourceObject {
            node: *first,
            size: object.size,
            chart: None,
            shape: None,
            span: span.clone(),
            whole: true,
        });
        let start = line.content.len();
        line.content.push_object(object, format.clone());
        line.runs.push(SourceRun {
            node: *first,
            span: span.clone(),
            whole: true,
            properties,
            format,
            wrappers: context.wrappers.clone(),
            pieces: vec![Piece {
                text: start..line.content.len(),
                span,
                kind: PieceKind::Object,
            }],
        });
    }

    fn format(&mut self, properties: Option<NodeId>, context: &Context, at: usize) -> TextFormat {
        TextFormat {
            revision: context.revision.clone(),
            link: context.link.clone(),
            comments: self.comments.covering(at),
            bookmarks: self.bookmarks.covering(at),
            control: self.controls.covering(at),
            ..text_format(self.tree, properties, self.theme)
        }
    }

    fn run(&mut self, node: NodeId, context: &Context, line: &mut Line) {
        let tree = self.tree;
        let properties = tree.child(node, ns::WORD, "rPr");
        let format = self.format(properties, context, tree.span(node).start);
        let mut pieces = Vec::new();
        for child in tree.elements(node) {
            if Some(child) == properties {
                continue;
            }
            let start = line.content.len();
            let kind = self.piece(child, &format, line);
            pieces.push(Piece {
                text: start..line.content.len(),
                span: tree.span(child),
                kind,
            });
        }
        // Пустой участок тоже получает место в тексте.
        if pieces.is_empty() {
            return;
        }
        line.runs.push(SourceRun {
            node,
            span: tree.span(node),
            whole: false,
            properties,
            format,
            wrappers: context.wrappers.clone(),
            pieces,
        });
    }

    fn piece(&mut self, node: NodeId, format: &TextFormat, line: &mut Line) -> PieceKind {
        let tree = self.tree;
        let content = &mut line.content;
        let known = tree.namespace(node) == ns::WORD;
        match tree.local_name(node) {
            "t" | "delText" if known => {
                content.push_text(&node_text(tree, node), format.clone());
                PieceKind::Text(node)
            }
            "tab" | "ptab" if known => mark(content, "\t", format),
            "cr" if known => mark(content, "\n", format),
            "noBreakHyphen" if known => mark(content, "\u{2011}", format),
            "softHyphen" if known => mark(content, "\u{AD}", format),
            "br" if known => match attribute(tree, node, "type").as_deref() {
                None | Some("textWrapping") => mark(content, "\n", format),
                Some("page") => self.object(node, ObjectKind::PageBreak, "", format, line),
                Some(_) => self.object(node, ObjectKind::Opaque, "", format, line),
            },
            "footnoteReference" if known => {
                let id = attribute(tree, node, "id").unwrap_or_default();
                self.object(node, ObjectKind::Footnote, &id, format, line)
            }
            "endnoteReference" if known => {
                let id = attribute(tree, node, "id").unwrap_or_default();
                self.object(node, ObjectKind::Endnote, &id, format, line)
            }
            "sym" if known => {
                let code = attribute(tree, node, "char").unwrap_or_default();
                self.object(node, ObjectKind::Opaque, &code, format, line)
            }
            "drawing" | "pict" | "object" if known => self.drawing(node, format, line),
            "ruby" if known => {
                let label = texts(tree, node);
                self.object(node, ObjectKind::Opaque, &label, format, line)
            }
            "AlternateContent" if tree.namespace(node) == COMPATIBILITY => {
                self.drawing(node, format, line)
            }
            _ => PieceKind::Hidden,
        }
    }

    fn object(
        &mut self,
        node: NodeId,
        kind: ObjectKind,
        label: &str,
        format: &TextFormat,
        line: &mut Line,
    ) -> PieceKind {
        self.push(node, InlineObject::new(kind, label), format, line)
    }

    fn push(
        &mut self,
        node: NodeId,
        mut object: InlineObject,
        format: &TextFormat,
        line: &mut Line,
    ) -> PieceKind {
        if matches!(object.kind, ObjectKind::Shape | ObjectKind::Opaque) {
            object.protected_citations = fields::citations(self.tree, &[node]);
        }
        object.origin = Some(self.objects.len() as u32);
        self.objects.push(SourceObject {
            node,
            size: object.size,
            chart: object.chart.as_ref().and_then(|own| own.source.clone()),
            shape: object.shape.clone(),
            span: self.tree.span(node),
            whole: false,
        });
        line.content.push_object(object, format.clone());
        PieceKind::Object
    }

    /// Фигура или группа. Её место в файле — новая запись из пары вариантов.
    fn shape(&mut self, node: NodeId, format: &TextFormat, line: &mut Line) -> Option<PieceKind> {
        let tree = self.tree;
        let drawing = shapes::drawing(tree, node)?;
        let reader = Shapes {
            tree,
            links: self.relations,
            theme: self.theme,
            styles: self.styles,
        };
        let shape = reader.read(drawing)?;
        let mut object = InlineObject::new(ObjectKind::Shape, label(tree, drawing));
        object.shape = Some(Box::new(shape));
        object.image_wrap = crate::wrapping::placement(tree, drawing);
        object.protected_size = picture_extents(tree, drawing).is_none();
        object.size = size(tree, drawing);
        let kind = self.push(node, object, format, line);
        if let Some(own) = self.objects.last_mut() {
            own.node = drawing;
        }
        Some(kind)
    }

    /// Рисунок с растровым изображением можно показать и удалить. Внедрённые
    /// объекты остаются защищёнными.
    fn drawing(&mut self, node: NodeId, format: &TextFormat, line: &mut Line) -> PieceKind {
        if let Some(kind) = self.shape(node, format, line) {
            return kind;
        }
        let tree = self.tree;
        let find = |namespace, name| tree.descendants_named(node, namespace, name).next();
        let embed = find(ns::DRAWING, "blip")
            .and_then(|blip| tree.attribute_ns(blip, ns::REL, "embed"))
            .and_then(|id| self.relations.target(&id))
            .map(str::to_owned);
        let plain = tree.is(node, ns::WORD, "drawing")
            && tree
                .descendants_named(node, ns::WORD, "txbxContent")
                .next()
                .is_none();
        let link = chart_link(tree, node).filter(|_| plain);
        let chart = link.and_then(|link| self.relations.chart(&link.value));
        let kind = match (embed.is_some() && plain, chart) {
            (_, Some(_)) => ObjectKind::Chart,
            (true, None) => ObjectKind::Image,
            (false, None) => ObjectKind::Opaque,
        };
        let mut object = InlineObject::new(kind, label(tree, node));
        object.resource = embed;
        object.chart = chart.cloned().map(Box::new);
        if kind.is_framed() {
            object.image_wrap = crate::wrapping::placement(tree, node);
        }
        if kind == ObjectKind::Image {
            object.look = crate::turning::read(tree, node);
        }
        object.protected_size = kind.is_framed() && picture_extents(tree, node).is_none();
        object.size = size(tree, node);
        self.push(node, object, format, line)
    }
}

/// Описание рисунка, а без него — имя.
fn label(tree: &XmlTree, drawing: NodeId) -> String {
    let mut named = tree.descendants_named(drawing, WORD_DRAWING, "docPr");
    let label = named.next().and_then(|node| {
        let text = tree.attribute(node, "descr");
        let text = text.filter(|text| !text.is_empty());
        text.or_else(|| tree.attribute(node, "name"))
    });
    label.unwrap_or_default().into_owned()
}

/// Размер рисунка в пунктах.
fn size(tree: &XmlTree, drawing: NodeId) -> Option<(f32, f32)> {
    let mut extents = tree.descendants_named(drawing, WORD_DRAWING, "extent");
    let node = extents.next()?;
    let side = |name| {
        let side = tree.attribute(node, name)?.parse::<f32>().ok()? / EMU;
        (0.0..20_000.0).contains(&side).then_some(side)
    };
    Some((side("cx")?, side("cy")?))
}

/// Ссылка рисунка на диаграмму. Диаграмма внутри группы не считается.
pub(crate) fn chart_link(tree: &XmlTree, drawing: NodeId) -> Option<Attribute<'_>> {
    let data = tree
        .descendants_named(drawing, ns::DRAWING, "graphicData")
        .next()?;
    let chart = tree.child(data, ns::CHART, "chart")?;
    let mut all = tree.attributes(chart).into_iter();
    all.find(|own| own.local == "id" && own.namespace == ns::REL)
}

/// Элементы с размером. Плавающие рисунки и составные преобразования требуют
/// отдельной вёрстки.
pub(crate) fn picture_extents(tree: &XmlTree, node: NodeId) -> Option<Vec<NodeId>> {
    let inline = tree.child(node, WORD_DRAWING, "inline").or_else(|| {
        crate::wrapping::placement(tree, node)?;
        tree.child(node, WORD_DRAWING, "anchor")
    })?;
    let extent = tree.child(inline, WORD_DRAWING, "extent")?;
    // У диаграммы и схемы свои части, их меняет запись объекта.
    if chart_link(tree, node).is_some() || Ids::of(tree, node).is_some() {
        return Some(vec![extent]);
    }
    // У группы меняется только её рамка, части растягиваются вместе с ней.
    if let Some(shape) = shapes::drawn(tree, node) {
        let own = ["spPr", "grpSpPr"];
        let own = own.iter().find_map(|name| piece(tree, shape, name))?;
        let inner = tree.path(own, ns::DRAWING, &["xfrm", "ext"])?;
        return Some(vec![extent, inner]);
    }
    let mut transforms = tree.descendants_named(inline, ns::DRAWING, "xfrm");
    let inner = tree.child(transforms.next()?, ns::DRAWING, "ext")?;
    if transforms.next().is_some() {
        return None;
    }
    for key in ["cx", "cy"] {
        let outer = tree.attribute(extent, key)?.parse::<u64>().ok()?;
        if tree.attribute(inner, key)?.parse::<u64>().ok()? != outer {
            return None;
        }
    }
    Some(vec![extent, inner])
}

fn mark(content: &mut Fragment, text: &str, format: &TextFormat) -> PieceKind {
    content.push_text(text, format.clone());
    PieceKind::Mark
}

/// Текст `w:t`. Без `xml:space="preserve"` Word отбрасывает крайние пробелы.
/// Управляющие символы заменяются, чтобы длина совпала с текстом модели.
pub(crate) fn node_text(tree: &XmlTree, node: NodeId) -> String {
    const XML: &str = "http://www.w3.org/XML/1998/namespace";
    let raw = tree.text(node);
    let preserved = tree.attributes(node).iter().any(|a| {
        a.local == "space"
            && (a.namespace == XML || a.namespace.is_empty())
            && a.value == "preserve"
    });
    let text = if preserved {
        raw.as_str()
    } else {
        raw.trim_matches([' ', '\t', '\n', '\r'])
    };
    text.chars()
        .filter(|symbol| !symbol.is_control() || matches!(symbol, '\t' | '\n' | '\r'))
        .map(|symbol| match symbol {
            '\t' | '\n' | '\r' => ' ',
            OBJECT => '\u{FFFD}',
            other => other,
        })
        .collect()
}

fn texts(tree: &XmlTree, node: NodeId) -> String {
    let nodes = tree.descendants(node).filter(|node| is_text(tree, *node));
    nodes.map(|text| tree.text(text)).collect()
}

/// Текст участка. В удалённом исправлением он записан другим элементом.
pub(super) fn is_text(tree: &XmlTree, node: NodeId) -> bool {
    tree.is(node, ns::WORD, "t") || tree.is(node, ns::WORD, "delText")
}
