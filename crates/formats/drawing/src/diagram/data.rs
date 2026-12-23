//! Узлы и связи части с данными схемы.

use std::collections::{HashMap, HashSet};

use ro_codecs::xml::{NodeId, XmlTree};
use ro_figures::MOST_NODES;
use ro_opc::ns;

use super::{DIAGRAM, PICTURE};
use crate::look::number;

const DEEPEST: usize = 32;

/// Узел данных: точка, её уровень и текст.
pub(super) struct Point {
    pub id: String,
    pub node: NodeId,
    pub level: usize,
}

struct Link {
    from: String,
    to: String,
    order: (u32, u32),
    is_shown: bool,
}

pub(super) struct Data {
    pub points: Vec<Point>,
    /// Узлы, которые показывает фигура рисунка, по порядку её абзацев.
    pub shown: HashMap<String, Vec<String>>,
}

/// Отношение готового рисунка.
pub(super) fn drawing_link(tree: &XmlTree) -> Option<(NodeId, String)> {
    let mut all = tree.descendants_named(tree.root(), PICTURE, "dataModelExt");
    let node = all.next()?;
    Some((node, tree.attribute(node, "relId")?.into_owned()))
}

/// Текст узла.
pub(super) fn words(tree: &XmlTree, point: NodeId) -> Option<NodeId> {
    tree.child(point, DIAGRAM, "t")
}

/// Один абзац из обычных участков: его текст заменяется без потерь.
pub(super) fn is_plain(tree: &XmlTree, point: NodeId) -> bool {
    let Some(words) = words(tree, point) else {
        return false;
    };
    let mut paragraphs = tree.children_named(words, ns::DRAWING, "p");
    let first = paragraphs.next();
    let is_single = paragraphs.next().is_none();
    let known = |node: NodeId| matches!(tree.local_name(node), "pPr" | "r" | "br" | "endParaRPr");
    is_single && first.is_some_and(|node| tree.elements(node).all(known))
}

impl Data {
    pub fn read(tree: &XmlTree) -> Option<Self> {
        let root = tree.root();
        if !tree.is(root, DIAGRAM, "dataModel") {
            return None;
        }
        let list = |name: &str, item: &'static str| {
            let list = tree.child(root, DIAGRAM, name);
            let all: Option<Vec<NodeId>> =
                list.map(|list| tree.children_named(list, DIAGRAM, item).collect());
            all.unwrap_or_default()
        };
        let mut known = HashMap::new();
        let mut start = None;
        for node in list("ptLst", "pt") {
            let id = tree.attribute(node, "modelId")?.into_owned();
            match tree.attribute(node, "type").as_deref() {
                Some("doc") => start = Some(id),
                None | Some("node" | "asst") => {
                    known.insert(id, node);
                }
                _ => {}
            }
        }
        let links = list("cxnLst", "cxn").into_iter().filter_map(|node| {
            let read = |name| Some(tree.attribute(node, name)?.into_owned());
            let is_shown = match tree.attribute(node, "type").as_deref() {
                None | Some("parOf") => false,
                Some("presOf") => true,
                _ => return None,
            };
            Some(Link {
                from: read("srcId")?,
                to: read("destId")?,
                order: (
                    number(tree, node, "srcOrd").unwrap_or(0),
                    number(tree, node, "destOrd").unwrap_or(0),
                ),
                is_shown,
            })
        });
        let (mut shows, mut parents): (Vec<Link>, Vec<Link>) =
            links.partition(|link| link.is_shown);
        parents.sort_by_key(|link| link.order);
        shows.sort_by_key(|link| (link.order.1, link.order.0));
        let mut children: HashMap<&str, Vec<&str>> = HashMap::new();
        for link in &parents {
            children.entry(&link.from).or_default().push(&link.to);
        }
        let start = start?;
        let mut points = Vec::new();
        let mut seen = HashSet::new();
        let below = |id: &str| children.get(id).into_iter().flatten().rev().copied();
        let mut rest: Vec<(&str, usize)> = below(&start).map(|id| (id, 0)).collect();
        while let Some((id, level)) = rest.pop() {
            let Some(node) = known.get(id).filter(|_| seen.insert(id)) else {
                continue;
            };
            if points.len() >= MOST_NODES || level > DEEPEST {
                return None;
            }
            points.push(Point {
                id: id.to_owned(),
                node: *node,
                level,
            });
            rest.extend(below(id).map(|id| (id, level + 1)));
        }
        let mut shown: HashMap<String, Vec<String>> = HashMap::new();
        for link in shows {
            shown.entry(link.to).or_default().push(link.from);
        }
        Some(Self { points, shown })
    }
}
