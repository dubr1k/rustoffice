//! Фигуры слайда.

use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::look::Context;
use ro_drawing::{Palette, Styles, chart};
use ro_opc::{Package, ns};
use ro_slides::shapes::{Effects, Fill, Geometry, Line, Look, Solid};
use ro_slides::{
    Frame, Group, HolderKey, LINE_BREAK, Layout, Master, Own, Playback, Shape, ShapeId, ShapeKind,
    Track, inherited,
};

use super::links::Links;
use super::master::Relationships;
use super::text::{body, body_shrink, paragraphs};
use super::{flag, number, tables, target};
use crate::PptxError;

pub(super) const COMPATIBILITY: &str =
    "http://schemas.openxmlformats.org/markup-compatibility/2006";

/// Тип и номер заполнителя.
pub(super) fn holder_key(tree: &XmlTree, node: NodeId) -> Option<HolderKey> {
    let properties = non_visual(tree, node)?;
    let node = tree
        .child(properties, ns::SLIDE, "nvPr")
        .and_then(|node| tree.child(node, ns::SLIDE, "ph"))?;
    Some(HolderKey {
        kind: tree.attribute(node, "type").map(|kind| kind.into_owned()),
        index: number(tree, node, "idx"),
    })
}

/// Узлы фигур в порядке слоёв. Порядок одинаков при чтении и записи.
pub(crate) fn shape_nodes(tree: &XmlTree) -> Vec<NodeId> {
    tree.path(tree.root(), ns::SLIDE, &["cSld", "spTree"])
        .map(|node| child_nodes(tree, node))
        .unwrap_or_default()
}

pub(crate) fn child_nodes(tree: &XmlTree, parent: NodeId) -> Vec<NodeId> {
    tree.elements(parent)
        .filter(|node| {
            let known = ["sp", "pic", "graphicFrame", "cxnSp", "grpSp", "contentPart"];
            known.iter().any(|name| tree.is(*node, ns::SLIDE, name))
                || tree.is(*node, COMPATIBILITY, "AlternateContent")
        })
        .collect()
}

pub(crate) fn non_visual(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    let names = [
        "nvSpPr",
        "nvPicPr",
        "nvGraphicFramePr",
        "nvCxnSpPr",
        "nvGrpSpPr",
    ];
    names
        .iter()
        .find_map(|name| tree.child(node, ns::SLIDE, name))
}

/// Записи одной фигуры: сама или виды для нового и старого PowerPoint.
pub(crate) fn variants(tree: &XmlTree, node: NodeId) -> Vec<NodeId> {
    if !tree.is(node, COMPATIBILITY, "AlternateContent") {
        return vec![node];
    }
    let branches = tree.elements(node);
    let nodes = branches.flat_map(|branch| child_nodes(tree, branch));
    nodes.flat_map(|node| variants(tree, node)).collect()
}

/// Узел `cNvPr` с номером и именем. У рукописного ввода он лежит в другом
/// пространстве имён.
pub(crate) fn naming(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    let known = non_visual(tree, node).or_else(|| {
        let mut own = tree.elements(node);
        own.find(|own| tree.local_name(*own).starts_with("nv"))
    })?;
    let mut inner = tree.elements(known);
    inner.find(|own| tree.local_name(*own) == "cNvPr")
}

/// Элемент, внутри которого записаны положение и заливка.
pub(crate) fn properties(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    ["spPr", "grpSpPr"]
        .iter()
        .find_map(|name| tree.child(node, ns::SLIDE, name))
}

/// Узел положения. У рамок диаграмм и таблиц он лежит прямо в фигуре.
pub(crate) fn transform(tree: &XmlTree, node: NodeId) -> Option<NodeId> {
    tree.child(node, ns::SLIDE, "xfrm")
        .or_else(|| tree.child(properties(tree, node)?, ns::DRAWING, "xfrm"))
}

pub(crate) fn corners(tree: &XmlTree, node: NodeId, offset: &str, size: &str) -> Option<Frame> {
    let at = tree.child(node, ns::DRAWING, offset)?;
    let size = tree.child(node, ns::DRAWING, size)?;
    let frame = Frame {
        x: number(tree, at, "x")?,
        y: number(tree, at, "y")?,
        width: number(tree, size, "cx")?,
        height: number(tree, size, "cy")?,
        rotation: number(tree, node, "rot").unwrap_or(0),
        flips: (
            flag(tree, node, "flipH") == Some(true),
            flag(tree, node, "flipV") == Some(true),
        ),
    };
    Some(frame.limited())
}

pub(super) fn frame(tree: &XmlTree, node: NodeId) -> Option<Frame> {
    corners(tree, transform(tree, node)?, "off", "ext")
}

/// Заметки докладчика: текст заполнителя `body`.
pub(super) fn notes(tree: &XmlTree) -> String {
    let context = Context::new(tree, &|_| None);
    notes_bodies(tree)
        .into_iter()
        .map(|body| {
            let lines = paragraphs(&context, body, Links::NONE);
            let lines: Vec<String> = lines.iter().map(|line| line.text()).collect();
            // Перенос внутри абзаца в поле заметок — обычная новая строка.
            lines.join("\n").replace(LINE_BREAK, "\n")
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn notes_bodies(tree: &XmlTree) -> Vec<NodeId> {
    shape_nodes(tree)
        .into_iter()
        .filter(|node| {
            holder_key(tree, *node).is_some_and(|key| key.kind.as_deref() == Some("body"))
        })
        .filter_map(|node| tree.child(node, ns::SLIDE, "txBody"))
        .collect()
}

/// Прямой вид фигуры. Внешнее `None` — свойство не задано.
#[derive(Default)]
pub(super) struct DirectLook {
    pub fill: Option<Fill>,
    pub line: Option<Line>,
    pub effects: Option<Effects>,
    pub solid: Option<Option<Solid>>,
}

pub(super) struct ShapeReader<'a> {
    pub package: &'a Package,
    pub context: Context<'a>,
    pub styles: &'a Styles,
    pub palette: &'a Palette,
    pub relationships: &'a Relationships,
    pub links: Links<'a>,
}

impl ShapeReader<'_> {
    pub fn all(&self, master: &Master, layout: &Layout) -> Result<Vec<Shape>, PptxError> {
        shape_nodes(self.context.tree)
            .into_iter()
            .map(|node| self.shape(node, master, layout))
            .collect()
    }

    pub fn shape(
        &self,
        node: NodeId,
        master: &Master,
        layout: &Layout,
    ) -> Result<Shape, PptxError> {
        let tree = self.context.tree;
        if tree.is(node, COMPATIBILITY, "AlternateContent") {
            let preview = self.fallback(node, master, layout).unwrap_or_default();
            return Ok(Shape {
                preview,
                ..self.alternate(node)
            });
        }
        let own = non_visual(tree, node).and_then(|node| tree.child(node, ns::SLIDE, "cNvPr"));
        let text = |name| {
            let value = own.and_then(|own| tree.attribute(own, name));
            value.map(|value| value.into_owned()).unwrap_or_default()
        };
        let frame = frame(tree, node);
        let holder = holder_key(tree, node);
        let direct = self.direct_look(node);
        let styled = self.styled_look(node);
        let geometry = properties(tree, node).and_then(|node| self.context.geometry(node));
        let mut shape = Shape {
            id: ShapeId(own.and_then(|own| number(tree, own, "id")).unwrap_or(0)),
            name: text("name"),
            description: text("descr"),
            is_text_box: tree
                .child(node, ns::SLIDE, "nvSpPr")
                .and_then(|node| tree.child(node, ns::SLIDE, "cNvSpPr"))
                .is_some_and(|node| flag(tree, node, "txBox") == Some(true)),
            geometry: geometry.unwrap_or_default(),
            link: own.and_then(|own| self.links.read(tree, own)),
            own: Own {
                frame: frame.is_some(),
                fill: direct.fill.is_some() || !styled.fill.is_none(),
                line: direct.line.is_some() || !styled.line.is_none(),
                effects: direct.effects.is_some() || !styled.effects.is_empty(),
                solid: direct.solid.is_some() || styled.solid.is_some(),
            },
            frame: frame.unwrap_or_default(),
            look: Look {
                fill: direct.fill.unwrap_or(styled.fill),
                line: direct.line.unwrap_or(styled.line),
                effects: direct.effects.unwrap_or(styled.effects),
                solid: direct.solid.unwrap_or(styled.solid),
            },
            ..Shape::default()
        };
        shape.kind = self.kind(node, &shape.geometry);
        let from = inherited(master, layout, holder.as_ref());
        shape.holder = holder;
        match tree.local_name(node) {
            "grpSp" => shape.group = self.group(node, master, layout)?,
            "graphicFrame" => {
                self.graphic(node, &mut shape)?;
                if shape.kind == ShapeKind::Unknown {
                    // Испорченный рисунок не мешает открыть презентацию.
                    let preview = self.preview(node, shape.frame, master, layout);
                    shape.preview = preview.unwrap_or_default();
                    if let Some(own) = self.graph(node, shape.frame) {
                        shape.kind = ShapeKind::Diagram;
                        shape.diagram = Some(Box::new(own));
                        shape.draw_diagram();
                    }
                }
            }
            "pic" => {
                let fill = tree.child(node, ns::SLIDE, "blipFill");
                shape.crop = fill.map(|node| self.context.crop(node)).unwrap_or_default();
                shape.track = self.track(node);
                shape.tone = fill.map(|node| self.context.tone(node)).unwrap_or_default();
                shape.resource = tree
                    .descendants_named(node, ns::DRAWING, "blip")
                    .find_map(|blip| tree.attribute_ns(blip, ns::REL, "embed"))
                    .and_then(|id| target(self.package, self.relationships, &id));
            }
            _ => {}
        }
        if let Some(node_body) = tree.child(node, ns::SLIDE, "txBody") {
            shape.body = body(&self.context, node_body);
            shape.body.color = self.font_color(node);
            shape.shrink = body_shrink(tree, node_body);
            shape.text = Some(paragraphs(&self.context, node_body, self.links));
        }
        shape.inherit(&from);
        Ok(shape)
    }

    /// Звук или видео изображения. Файл внутри презентации важнее ссылки.
    fn track(&self, node: NodeId) -> Option<Track> {
        let tree = self.context.tree;
        let own = non_visual(tree, node).and_then(|node| tree.child(node, ns::SLIDE, "nvPr"))?;
        let kinds = [
            ("videoFile", true),
            ("quickTimeFile", true),
            ("audioFile", false),
            ("wavAudioFile", false),
        ];
        let legacy = kinds
            .iter()
            .find_map(|(name, is_video)| Some((tree.child(own, ns::DRAWING, name)?, *is_video)));
        let id = |node: NodeId, name: &str| tree.attribute_ns(node, ns::REL, name);
        const P14: &str = "http://schemas.microsoft.com/office/powerpoint/2010/main";
        let media = tree.descendants_named(own, P14, "media").next();
        let trim = media.and_then(|node| tree.child(node, P14, "trim"));
        // Время здесь бывает с долями миллисекунды.
        let part = |name: &str| {
            let text = tree.attribute(trim?, name)?;
            let value = text.trim().parse::<f64>().ok()?;
            value.is_finite().then_some(value as u32)
        };
        let playback = Playback {
            trim: (part("st").unwrap_or(0), part("end").unwrap_or(0)),
            ..Playback::default()
        };
        let embedded = media.and_then(|node| id(node, "embed"));
        let link = legacy.and_then(|(link, _)| id(link, "link").or_else(|| id(link, "embed")));
        let ids = [embedded, link];
        let inside = ids
            .iter()
            .flatten()
            .find_map(|id| target(self.package, self.relationships, id));
        if let Some(resource) = inside {
            // Слайд PowerPoint 2010 может содержать только p14:media.
            // Вид определяем по типу части пакета, без обращения к записи.
            let is_video = match legacy {
                Some((_, video)) => video,
                None => {
                    let mime = self.package.content_type(&resource).ok()??;
                    match mime.split_once('/')?.0 {
                        kind if kind.eq_ignore_ascii_case("video") => true,
                        kind if kind.eq_ignore_ascii_case("audio") => false,
                        _ => return None,
                    }
                }
            };
            return Some(Track {
                is_video,
                resource,
                is_external: false,
                is_narration: false,
                playback,
            });
        }
        let (_, is_video) = legacy?;
        let known = self.relationships.iter();
        let mut known = known.filter(|known| known.is_external());
        let outside = known.find(|known| ids.iter().flatten().any(|id| *known.id == **id))?;
        Some(Track {
            is_video,
            resource: outside.target.clone(),
            is_external: true,
            is_narration: false,
            playback,
        })
    }

    /// Новый вид содержимого вместе с запасным. Показывается рамка запасного.
    fn alternate(&self, node: NodeId) -> Shape {
        let tree = self.context.tree;
        let inner = tree
            .descendants(node)
            .find(|child| non_visual(tree, *child).is_some());
        let mut shape = Shape {
            kind: ShapeKind::Unknown,
            ..Shape::default()
        };
        if let Some(inner) = inner {
            let own = non_visual(tree, inner).and_then(|node| tree.child(node, ns::SLIDE, "cNvPr"));
            if let Some(own) = own {
                shape.id = ShapeId(number(tree, own, "id").unwrap_or(0));
                shape.name = tree.attribute(own, "name").unwrap_or_default().into_owned();
            }
            shape.frame = frame(tree, inner).unwrap_or_default();
            shape.own.frame = true;
            let direct = self.direct_look(inner);
            shape.look.fill = direct.fill.unwrap_or_default();
            shape.look.line = direct.line.unwrap_or_default();
        }
        shape
    }

    fn kind(&self, node: NodeId, geometry: &Geometry) -> ShapeKind {
        match self.context.tree.local_name(node) {
            "pic" => ShapeKind::Picture,
            "cxnSp" => ShapeKind::Line,
            "grpSp" => ShapeKind::Group,
            "sp" if geometry.is_open() => ShapeKind::Line,
            "sp" => ShapeKind::Figure,
            _ => ShapeKind::Unknown,
        }
    }

    /// Вид, записанный у самой фигуры.
    pub fn direct_look(&self, node: NodeId) -> DirectLook {
        let (context, tree) = (&self.context, self.context.tree);
        let Some(own) = properties(tree, node) else {
            return DirectLook::default();
        };
        let styled = self.styled_look(node).line;
        DirectLook {
            fill: context.fill(own),
            line: tree
                .child(own, ns::DRAWING, "ln")
                .map(|line| context.line(line, &styled)),
            effects: context.effects(own),
            solid: context.solid(own),
        }
    }

    /// Вид по ссылкам на стили темы из `style`.
    fn styled_look(&self, node: NodeId) -> Look {
        let (context, tree) = (&self.context, self.context.tree);
        let style = tree.child(node, ns::SLIDE, "style");
        let reference = |name: &str| {
            let node = tree.child(style?, ns::DRAWING, name)?;
            let index = number::<usize>(tree, node, "idx").unwrap_or(0);
            (index > 0).then(|| (index, context.color_in(node)))
        };
        let styles = self.styles;
        Look {
            fill: reference("fillRef")
                .and_then(|(index, color)| styles.fill(index, color.as_ref()))
                .unwrap_or_default(),
            line: reference("lnRef")
                .and_then(|(index, color)| styles.line(index, color.as_ref()))
                .unwrap_or_default(),
            effects: reference("effectRef")
                .and_then(|(index, color)| styles.effects(index, color.as_ref()))
                .unwrap_or_default(),
            solid: reference("effectRef")
                .and_then(|(index, color)| styles.solid(index, color.as_ref())),
        }
    }

    fn font_color(&self, node: NodeId) -> Option<ro_slides::shapes::Color> {
        let tree = self.context.tree;
        let style = tree.child(node, ns::SLIDE, "style")?;
        self.context
            .color_in(tree.child(style, ns::DRAWING, "fontRef")?)
    }

    fn group(
        &self,
        node: NodeId,
        master: &Master,
        layout: &Layout,
    ) -> Result<Option<Group>, PptxError> {
        let tree = self.context.tree;
        let space = transform(tree, node).and_then(|node| corners(tree, node, "chOff", "chExt"));
        let shapes = child_nodes(tree, node)
            .into_iter()
            .map(|child| self.shape(child, master, layout))
            .collect::<Result<_, _>>()?;
        Ok(Some(Group {
            space: Frame {
                rotation: 0,
                flips: (false, false),
                ..space.unwrap_or_default()
            },
            shapes,
        }))
    }

    fn graphic(&self, node: NodeId, shape: &mut Shape) -> Result<(), PptxError> {
        let tree = self.context.tree;
        let part = tree
            .descendants_named(node, ns::CHART, "chart")
            .find_map(|chart| tree.attribute_ns(chart, ns::REL, "id"))
            .and_then(|id| target(self.package, self.relationships, &id));
        if let Some(part) = part {
            shape.kind = ShapeKind::Chart;
            shape.chart = chart::read(&self.package.xml(&part)?, self.palette);
            shape.resource = Some(part);
        } else if let Some(table) = tree.descendants_named(node, ns::DRAWING, "tbl").next() {
            // Таблица, которая почти вся состоит из пропусков, остаётся рамкой.
            if let Some(table) = tables::table(&self.context, table, self.links) {
                shape.kind = ShapeKind::Table;
                shape.table = Some(table);
            }
        }
        Ok(())
    }
}
