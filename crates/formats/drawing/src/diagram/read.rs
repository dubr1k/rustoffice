//! Чтение схемы: узлы берутся из данных, вид — из готового рисунка.

use std::collections::HashMap;
use std::sync::Arc;

use ro_codecs::Limits;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_figures::{Art, Diagram, DiagramKind, DiagramLook, Figure, Frame, Node, Paragraph, Part};
use ro_opc::{Package, Relationship, ns};
use ro_shapes::Color;

use super::data::{Data, drawing_link, is_plain, words};
use super::write::{drawing_xml, is_apart};
use super::{DIAGRAM, Ids, OWN, PICTURE};
use crate::Styles;
use crate::figure::{Reader, body, piece};
use crate::look::{Context, number};

/// Кегль рисунка, у которого он не записан.
const TEXT_SIZE: u32 = 1800;

struct Stored {
    bytes: Arc<[u8]>,
    /// Изображения готового рисунка по номеру отношения.
    links: Vec<(String, String)>,
}

/// Части всех схем, на которые ссылается документ, лист или слайд.
#[derive(Default)]
pub struct Store {
    parts: HashMap<String, Stored>,
    limits: Limits,
}

/// Фигура рисунка: её номер, узел и части, на которые она разобрана.
pub(super) struct Drawn {
    pub id: String,
    /// Текст фигуры в файле.
    pub text: Option<NodeId>,
    /// Часть модели, в которой лежит текст.
    pub part: usize,
}

impl Store {
    pub fn new(package: &Package, relationships: &[Relationship]) -> Self {
        const KINDS: [&str; 4] = [
            "diagramData",
            "diagramLayout",
            "diagramColors",
            "diagramDrawing",
        ];
        let mut parts = HashMap::new();
        for known in relationships.iter().filter(|known| !known.is_external()) {
            if !KINDS.iter().any(|kind| known.is_kind(kind)) {
                continue;
            }
            let Ok(bytes) = package.part(&known.target) else {
                continue;
            };
            let links = package.relationships(&known.target).unwrap_or_default();
            let links = links.into_iter().filter(|known| !known.is_external());
            let stored = Stored {
                bytes: bytes.into(),
                links: links.map(|known| (known.id, known.target)).collect(),
            };
            parts.insert(known.id.clone(), stored);
        }
        Self {
            parts,
            limits: *package.limits(),
        }
    }

    fn tree(&self, id: &str) -> Option<XmlTree> {
        let own = self.parts.get(id)?;
        XmlTree::parse("diagram", &own.bytes, &self.limits).ok()
    }

    /// Схема или `None`, если показать её нечем. `size` — рамка в EMU. Без неё
    /// берётся область, которую занимает сам рисунок.
    pub fn read(&self, ids: &Ids, styles: &Styles, size: Option<(i64, i64)>) -> Option<Diagram> {
        let data = self.tree(&ids.0[0])?;
        let picture = drawing_link(&data)?.1;
        let drawing = self.parts.get(&picture)?;
        let graph = Data::read(&data)?;
        let none = |_: &str| None;
        let context = Context::new(&data, &none);
        let nodes = graph.points.iter().map(|point| {
            let own = words(&data, point.node);
            let own = own.map(|node| body(&context, node, TEXT_SIZE, None));
            let first = own.and_then(|own| own.paragraphs.into_iter().next());
            Node {
                text: first.as_ref().map_or_else(String::new, Paragraph::text),
                level: point.level,
                ..Node::default()
            }
        });
        let nodes: Vec<Node> = nodes.collect();
        if let (Some((kind, color)), Some(size)) = (self.own(ids), size) {
            let own = Diagram {
                nodes: nodes.clone(),
                look: DiagramLook::Own { kind, color },
            };
            // Office перерисовал схему по-своему: показываем его рисунок.
            if drawing_xml(&own, size).as_bytes() == drawing.bytes.as_ref() {
                return Some(own);
            }
        }
        let tree = self.tree(&picture)?;
        let resource = |id: &str| {
            let mut links = drawing.links.iter();
            links.find(|(own, _)| own == id).map(|own| own.1.clone())
        };
        let context = Context::new(&tree, &resource);
        let (parts, drawn) = parts(context, styles, size)?;
        let mut nodes = nodes;
        for (node, point) in nodes.iter_mut().zip(&graph.points) {
            node.id = point.id.clone();
            node.spots = spots(&graph, &parts, &drawn, node);
            node.is_locked = node.spots.is_empty() || !is_plain(&data, point.node);
        }
        Some(Diagram {
            nodes,
            look: DiagramLook::Drawn(parts),
        })
    }

    /// Вид и цвет схемы с нашей раскладкой.
    fn own(&self, ids: &Ids) -> Option<(DiagramKind, Color)> {
        let layout = self.tree(&ids.0[1])?;
        let name = layout.attribute(layout.root(), "uniqueId")?;
        let kind = DiagramKind::parse(name.strip_prefix(OWN)?)?;
        let colors = self.tree(&ids.0[3])?;
        let mut labels = colors.children_named(colors.root(), DIAGRAM, "styleLbl");
        let label = labels.find(|node| {
            let name = colors.attribute(*node, "name");
            name.as_deref() == Some("node1")
        })?;
        let fill = colors.child(label, DIAGRAM, "fillClrLst")?;
        let color = Context::new(&colors, &|_| None).color_in(fill)?;
        Some((kind, color))
    }
}

/// Фигуры готового рисунка в порядке файла.
pub(super) fn shapes(tree: &XmlTree) -> Vec<NodeId> {
    let list = tree.child(tree.root(), PICTURE, "spTree");
    let all = list.map(|list| tree.children_named(list, PICTURE, "sp").collect());
    all.unwrap_or_default()
}

fn frame(tree: &XmlTree, node: NodeId) -> Option<Frame> {
    let at = tree.child(node, ns::DRAWING, "off")?;
    let size = tree.child(node, ns::DRAWING, "ext")?;
    Some(Frame {
        x: number(tree, at, "x")?,
        y: number(tree, at, "y")?,
        width: number(tree, size, "cx")?,
        height: number(tree, size, "cy")?,
    })
}

fn parts(
    context: Context<'_>,
    styles: &Styles,
    size: Option<(i64, i64)>,
) -> Option<(Vec<Part>, Vec<Drawn>)> {
    let tree = context.tree;
    let reader = Reader {
        context,
        styles,
        size: TEXT_SIZE,
        words: None,
    };
    let (mut parts, mut drawn) = (Vec::new(), Vec::new());
    for node in shapes(tree) {
        let Some(Art::Figure(figure)) = reader.art(node) else {
            continue;
        };
        let mut figure = *figure;
        let place = piece(tree, node, "spPr")
            .and_then(|own| tree.child(own, ns::DRAWING, "xfrm"))
            .and_then(|own| frame(tree, own))
            .unwrap_or_default();
        let turn = piece(tree, node, "txXfrm");
        let angle = turn.and_then(|own| number(tree, own, "rot")).unwrap_or(0);
        let area = turn.and_then(|own| frame(tree, own));
        // Место текста задано отдельно от контура.
        let label = area
            .filter(|_| is_apart(tree, node))
            .filter(|_| figure.body.is_some())
            .map(|frame| Part {
                frame,
                figure: Figure {
                    body: figure.body.take(),
                    rotation: angle,
                    ..Figure::default()
                },
            });
        parts.push(Part {
            frame: place,
            figure,
        });
        parts.extend(label);
        let id = tree.attribute(node, "modelId").unwrap_or_default();
        drawn.push(Drawn {
            id: id.into_owned(),
            text: piece(tree, node, "txBody"),
            part: parts.len() - 1,
        });
    }
    let far = |side: fn(&Frame) -> f64| {
        parts
            .iter()
            .map(|part| side(&part.frame))
            .fold(0.0, f64::max)
    };
    let space = match size {
        Some((width, height)) => (width as f64, height as f64),
        None => (far(|own| own.x + own.width), far(|own| own.y + own.height)),
    };
    if parts.is_empty() || space.0 <= 0.0 || space.1 <= 0.0 {
        return None;
    }
    for part in &mut parts {
        part.frame.x /= space.0;
        part.frame.width /= space.0;
        part.frame.y /= space.1;
        part.frame.height /= space.1;
    }
    Some((parts, drawn))
}

/// Абзацы рисунка, в которых стоит текст узла.
fn spots(graph: &Data, parts: &[Part], drawn: &[Drawn], node: &Node) -> Vec<(usize, usize)> {
    let mut output = Vec::new();
    for shape in drawn {
        let Some(own) = graph.shown.get(&shape.id) else {
            continue;
        };
        let places = own.iter().enumerate();
        let places: Vec<usize> = places
            .filter(|(_, id)| **id == node.id)
            .map(|(at, _)| at)
            .collect();
        if places.is_empty() {
            continue;
        }
        let body = parts[shape.part].figure.body.as_ref();
        let Some(body) = body.filter(|_| shape.text.is_some()) else {
            // Фигура без текста: значок рядом с узлом.
            continue;
        };
        let is_here = |at: &usize| {
            let paragraph = body.paragraphs.get(*at);
            paragraph.is_some_and(|own| own.text() == node.text)
        };
        let found = places.into_iter().find(is_here).or_else(|| {
            // Порядок абзацев бывает иным. Повторы не различить.
            let mut same = (0..body.paragraphs.len()).filter(is_here);
            same.next().filter(|_| same.next().is_none())
        });
        match found {
            Some(at) => output.push((shape.part, at)),
            None => return Vec::new(),
        }
    }
    output
}
