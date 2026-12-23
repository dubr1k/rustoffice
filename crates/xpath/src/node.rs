//! Узлы документа, какими их видит XPath: соседние куски текста, `CDATA` и
//! коды символов составляют один текстовый узел.

use ro_codecs::xml::{NodeId, NodeKind, XmlTree};

use crate::parse::Axis;

/// Порядок вариантов и полей даёт порядок документа: атрибуты идут сразу за
/// своим элементом и до его содержимого.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Node {
    Document,
    /// Второе поле — номер атрибута с единицы, ноль означает сам узел.
    Inside(NodeId, u32),
}

fn is_text(kind: NodeKind) -> bool {
    matches!(kind, NodeKind::Text | NodeKind::CData | NodeKind::Reference)
}

/// Текст в начале узла и всё, что продолжает его без разрыва.
fn run(tree: &XmlTree, first: NodeId) -> String {
    let mut output = String::new();
    let siblings = tree.parent(first).into_iter();
    let siblings = siblings.flat_map(|parent| tree.children(parent));
    for node in siblings.skip_while(|node| *node != first) {
        if !is_text(tree.kind(node)) {
            break;
        }
        output.push_str(&tree.text(node));
    }
    output
}

fn children(tree: &XmlTree, node: Node) -> Vec<Node> {
    let Node::Inside(id, 0) = node else {
        return match node {
            Node::Document => vec![Node::Inside(tree.root(), 0)],
            Node::Inside(..) => Vec::new(),
        };
    };
    let mut output = Vec::new();
    let mut after_text = false;
    for child in tree.children(id) {
        let is_text = is_text(tree.kind(child));
        if !(is_text && after_text) {
            output.push(Node::Inside(child, 0));
        }
        after_text = is_text;
    }
    output
}

fn below(tree: &XmlTree, node: Node, output: &mut Vec<Node>) {
    let mut waiting = children(tree, node);
    waiting.reverse();
    while let Some(next) = waiting.pop() {
        output.push(next);
        let mut inner = children(tree, next);
        inner.reverse();
        waiting.append(&mut inner);
    }
}

fn parent(tree: &XmlTree, node: Node) -> Option<Node> {
    match node {
        Node::Document => None,
        Node::Inside(id, 0) => Some(match tree.parent(id) {
            Some(parent) => Node::Inside(parent, 0),
            None => Node::Document,
        }),
        Node::Inside(id, _) => Some(Node::Inside(id, 0)),
    }
}

fn above(tree: &XmlTree, node: Node) -> Vec<Node> {
    std::iter::successors(parent(tree, node), |node| parent(tree, *node)).collect()
}

fn siblings(tree: &XmlTree, node: Node, is_after: bool) -> Vec<Node> {
    // У атрибутов соседей нет.
    let (Node::Inside(_, 0), Some(parent)) = (node, parent(tree, node)) else {
        return Vec::new();
    };
    let all = children(tree, parent).into_iter();
    match is_after {
        true => all.filter(|other| *other > node).collect(),
        false => all.filter(|other| *other < node).rev().collect(),
    }
}

/// Узлы оси в её собственном направлении.
pub fn along(tree: &XmlTree, axis: Axis, node: Node) -> Vec<Node> {
    let with_own = |mut rest: Vec<Node>| {
        rest.insert(0, node);
        rest
    };
    let descendants = || {
        let mut output = Vec::new();
        below(tree, node, &mut output);
        output
    };
    // Всё после узла или до него, кроме предков и потомков.
    let outside = |is_after: bool| {
        let mut output = Vec::new();
        for level in with_own(above(tree, node)) {
            for sibling in siblings(tree, level, is_after) {
                let from = output.len();
                output.push(sibling);
                below(tree, sibling, &mut output);
                if !is_after {
                    output[from..].reverse();
                }
            }
        }
        output
    };
    match axis {
        Axis::Own => vec![node],
        Axis::Parent => parent(tree, node).into_iter().collect(),
        Axis::Child => children(tree, node),
        Axis::Attribute => match node {
            Node::Inside(id, 0) => (1..=tree.attributes(id).len() as u32)
                .map(|index| Node::Inside(id, index))
                .collect(),
            _ => Vec::new(),
        },
        Axis::Descendant => descendants(),
        Axis::DescendantOrSelf => with_own(descendants()),
        Axis::Ancestor => above(tree, node),
        Axis::AncestorOrSelf => with_own(above(tree, node)),
        Axis::FollowingSibling => siblings(tree, node, true),
        Axis::PrecedingSibling => siblings(tree, node, false),
        Axis::Following => {
            let mut output = outside(true);
            if let Node::Inside(id, 1..) = node {
                below(tree, Node::Inside(id, 0), &mut output);
                output.sort_unstable();
            }
            output
        }
        Axis::Preceding => outside(false),
        // Узлов пространств имён в выборке нет, как и в MSXML.
        Axis::Namespace => Vec::new(),
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Document,
    Element,
    Attribute,
    Text,
    Comment,
    Instruction,
}

pub fn kind(tree: &XmlTree, node: Node) -> Kind {
    match node {
        Node::Document => Kind::Document,
        Node::Inside(_, 1..) => Kind::Attribute,
        Node::Inside(id, 0) => match tree.kind(id) {
            NodeKind::Element => Kind::Element,
            NodeKind::Other if tree.raw(id).starts_with("<!--") => Kind::Comment,
            NodeKind::Other => Kind::Instruction,
            _ => Kind::Text,
        },
    }
}

/// Пространство имён, имя без префикса и имя как в файле.
pub fn name(tree: &XmlTree, node: Node) -> (String, String, String) {
    match (node, kind(tree, node)) {
        (Node::Inside(id, _), Kind::Element) => (
            tree.namespace(id).to_owned(),
            tree.local_name(id).to_owned(),
            tree.qualified_name(id).to_owned(),
        ),
        (Node::Inside(id, index), Kind::Attribute) => {
            let attributes = tree.attributes(id);
            let Some(own) = attributes.get(index as usize - 1) else {
                return Default::default();
            };
            let written = tree.source()[own.full_range.clone()].trim_start();
            let written = written.split(['=', ' ', '\t', '\r', '\n']).next();
            (
                own.namespace.to_owned(),
                own.local.to_owned(),
                written.unwrap_or_default().to_owned(),
            )
        }
        (Node::Inside(id, _), Kind::Instruction) => {
            let raw = tree.raw(id).trim_start_matches("<?");
            let end = raw.find(|c: char| c.is_whitespace() || c == '?');
            let target = raw[..end.unwrap_or(raw.len())].to_owned();
            (String::new(), target.clone(), target)
        }
        _ => Default::default(),
    }
}

/// Строковое значение узла.
pub fn text(tree: &XmlTree, node: Node) -> String {
    match (node, kind(tree, node)) {
        (Node::Document, _) => tree.text(tree.root()),
        (Node::Inside(id, index), Kind::Attribute) => {
            let attributes = tree.attributes(id);
            let own = attributes.get(index as usize - 1);
            own.map_or_else(String::new, |own| own.value.to_string())
        }
        (Node::Inside(id, _), Kind::Element) => tree.text(id),
        (Node::Inside(id, _), Kind::Text) => run(tree, id),
        (Node::Inside(id, _), Kind::Comment) => {
            let raw = tree.raw(id).strip_prefix("<!--");
            let raw = raw.and_then(|raw| raw.strip_suffix("-->"));
            raw.unwrap_or_default().to_owned()
        }
        (Node::Inside(id, _), _) => {
            let raw = tree.raw(id).trim_start_matches("<?");
            let raw = raw.strip_suffix("?>").unwrap_or(raw);
            let body = raw.split_once(char::is_whitespace);
            body.map_or_else(String::new, |(_, body)| body.trim_start().to_owned())
        }
    }
}
