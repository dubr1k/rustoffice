//! Дерево страницы, которое строит парсер.

use std::borrow::Cow;
use std::cell::RefCell;

use html5ever::interface::{ElemName, ElementFlags, NodeOrText, QuirksMode, TreeSink};
use html5ever::tendril::{StrTendril, TendrilSink};
use html5ever::{Attribute, LocalName, Namespace, ParseOpts, QualName, parse_document};

pub(crate) struct Node {
    /// Имя элемента. У текста и служебных узлов его нет.
    name: Option<QualName>,
    attributes: Vec<Attribute>,
    pub text: String,
    pub children: Vec<usize>,
    parent: Option<usize>,
}

impl Node {
    fn new(name: Option<QualName>) -> Self {
        Self {
            name,
            attributes: Vec::new(),
            text: String::new(),
            children: Vec::new(),
            parent: None,
        }
    }

    pub fn tag(&self) -> &str {
        self.name.as_ref().map_or("", |name| &*name.local)
    }

    pub fn is_text(&self) -> bool {
        self.name.is_none()
    }

    /// Имена и значения всех атрибутов.
    pub fn attributes(&self) -> Vec<(String, String)> {
        let all = self.attributes.iter();
        all.map(|own| (own.name.local.to_string(), own.value.to_string()))
            .collect()
    }

    pub fn attribute(&self, name: &str) -> Option<&str> {
        let mut all = self.attributes.iter();
        all.find(|own| &*own.name.local == name)
            .map(|own| &*own.value)
    }
}

/// Узлы страницы. Первый — сам документ.
pub(crate) fn parse(html: &str) -> Vec<Node> {
    let sink = Sink {
        nodes: RefCell::new(vec![Node::new(None)]),
    };
    parse_document(sink, ParseOpts::default()).one(StrTendril::from(html))
}

struct Sink {
    nodes: RefCell<Vec<Node>>,
}

/// Имя дешевле скопировать, чем держать заимствование дерева.
#[derive(Debug)]
struct Name(QualName);

impl ElemName for Name {
    fn ns(&self) -> &Namespace {
        &self.0.ns
    }

    fn local_name(&self) -> &LocalName {
        &self.0.local
    }
}

impl Sink {
    fn add(&self, node: Node) -> usize {
        let mut nodes = self.nodes.borrow_mut();
        nodes.push(node);
        nodes.len() - 1
    }

    /// Отцепляет узел от прежнего места.
    fn detach(&self, id: usize) {
        let mut nodes = self.nodes.borrow_mut();
        if let Some(parent) = nodes[id].parent.take() {
            nodes[parent].children.retain(|child| *child != id);
        }
    }

    /// Ставит содержимое на место `at` среди потомков.
    fn put(&self, parent: usize, at: usize, child: NodeOrText<usize>) {
        match child {
            NodeOrText::AppendNode(id) => {
                let mut nodes = self.nodes.borrow_mut();
                nodes[id].parent = Some(parent);
                nodes[parent].children.insert(at, id);
            }
            NodeOrText::AppendText(text) => {
                let before = {
                    let nodes = self.nodes.borrow();
                    let before = at.checked_sub(1).map(|at| nodes[parent].children[at]);
                    before.filter(|id| nodes[*id].is_text())
                };
                if let Some(id) = before {
                    self.nodes.borrow_mut()[id].text.push_str(&text);
                    return;
                }
                let mut node = Node::new(None);
                node.text = text.to_string();
                node.parent = Some(parent);
                let id = self.add(node);
                self.nodes.borrow_mut()[parent].children.insert(at, id);
            }
        }
    }
}

impl TreeSink for Sink {
    type Handle = usize;
    type Output = Vec<Node>;
    type ElemName<'a> = Name;

    fn finish(self) -> Vec<Node> {
        self.nodes.into_inner()
    }

    fn parse_error(&self, _: Cow<'static, str>) {}

    fn get_document(&self) -> usize {
        0
    }

    fn elem_name<'a>(&'a self, target: &'a usize) -> Name {
        let name = self.nodes.borrow()[*target].name.clone();
        Name(
            name.unwrap_or_else(|| QualName::new(None, Namespace::default(), LocalName::default())),
        )
    }

    fn create_element(&self, name: QualName, attrs: Vec<Attribute>, _: ElementFlags) -> usize {
        let mut node = Node::new(Some(name));
        node.attributes = attrs;
        self.add(node)
    }

    // Комментарии и указания остаются пустыми узлами.
    fn create_comment(&self, _: StrTendril) -> usize {
        self.add(Node::new(None))
    }

    fn create_pi(&self, _: StrTendril, _: StrTendril) -> usize {
        self.add(Node::new(None))
    }

    fn append(&self, parent: &usize, child: NodeOrText<usize>) {
        if let NodeOrText::AppendNode(id) = &child {
            self.detach(*id);
        }
        let at = self.nodes.borrow()[*parent].children.len();
        self.put(*parent, at, child);
    }

    fn append_based_on_parent_node(
        &self,
        element: &usize,
        previous: &usize,
        child: NodeOrText<usize>,
    ) {
        let has_parent = self.nodes.borrow()[*element].parent.is_some();
        match has_parent {
            true => self.append_before_sibling(element, child),
            false => self.append(previous, child),
        }
    }

    fn append_doctype_to_document(&self, _: StrTendril, _: StrTendril, _: StrTendril) {}

    fn get_template_contents(&self, target: &usize) -> usize {
        *target
    }

    fn same_node(&self, x: &usize, y: &usize) -> bool {
        x == y
    }

    fn set_quirks_mode(&self, _: QuirksMode) {}

    fn append_before_sibling(&self, sibling: &usize, child: NodeOrText<usize>) {
        if let NodeOrText::AppendNode(id) = &child {
            self.detach(*id);
        }
        let place = {
            let nodes = self.nodes.borrow();
            nodes[*sibling].parent.and_then(|parent| {
                let mut all = nodes[parent].children.iter();
                Some((parent, all.position(|id| id == sibling)?))
            })
        };
        if let Some((parent, at)) = place {
            self.put(parent, at, child);
        }
    }

    fn add_attrs_if_missing(&self, target: &usize, attrs: Vec<Attribute>) {
        let mut nodes = self.nodes.borrow_mut();
        let own = &mut nodes[*target].attributes;
        for attribute in attrs {
            if !own.iter().any(|known| known.name == attribute.name) {
                own.push(attribute);
            }
        }
    }

    fn remove_from_parent(&self, target: &usize) {
        self.detach(*target);
    }

    fn reparent_children(&self, node: &usize, parent: &usize) {
        let mut nodes = self.nodes.borrow_mut();
        let children = std::mem::take(&mut nodes[*node].children);
        for child in &children {
            nodes[*child].parent = Some(*parent);
        }
        nodes[*parent].children.extend(children);
    }
}
