use std::borrow::Cow;
use std::ops::Range;
use std::sync::Arc;

use super::names::normalize_namespace;
use crate::{CodecError, Limits};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub(super) u32);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NodeKind {
    Element,
    Text,
    CData,
    Reference,
    /// Комментарий или инструкция обработки.
    Other,
}

#[derive(Debug, Clone)]
pub(super) struct Node {
    pub kind: NodeKind,
    pub parent: u32,
    pub next: u32,
    pub first: u32,
    /// Номер пространства имён элемента, 0 — без пространства.
    pub namespace: u32,
    pub scope: u32,
    pub start: u32,
    pub end: u32,
    /// Граница открывающего тега. У пустого элемента совпадает с концом.
    pub open_end: u32,
    /// Начало закрывающего тега. У пустого элемента совпадает с концом.
    pub close_start: u32,
}

pub(super) const NONE: u32 = u32::MAX;

#[derive(Debug, Clone, Default)]
pub(super) struct Scope {
    pub parent: Option<u32>,
    pub declarations: Vec<(String, u32)>,
}

/// Разобранная часть вместе с исходным текстом.
#[derive(Debug, Clone)]
pub struct XmlTree {
    pub(super) source: Arc<str>,
    pub(super) nodes: Vec<Node>,
    pub(super) scopes: Vec<Scope>,
    pub(super) namespaces: Vec<String>,
    pub(super) root: u32,
}

/// Атрибут с уже снятым экранированием и диапазоном значения без кавычек.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Attribute<'a> {
    pub namespace: &'a str,
    pub local: &'a str,
    pub value: Cow<'a, str>,
    pub value_range: Range<usize>,
    /// Диапазон атрибута целиком вместе с предшествующим пробелом.
    pub full_range: Range<usize>,
}

impl XmlTree {
    pub fn parse(place: &str, bytes: &[u8], limits: &Limits) -> Result<Self, CodecError> {
        super::parse::parse(place, bytes, limits)
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn root(&self) -> NodeId {
        NodeId(self.root)
    }

    pub fn len(&self) -> usize {
        self.nodes.len()
    }

    pub fn is_empty(&self) -> bool {
        self.nodes.is_empty()
    }

    fn node(&self, id: NodeId) -> &Node {
        &self.nodes[id.0 as usize]
    }

    pub fn kind(&self, id: NodeId) -> NodeKind {
        self.node(id).kind
    }

    pub fn parent(&self, id: NodeId) -> Option<NodeId> {
        let parent = self.node(id).parent;
        (parent != NONE).then_some(NodeId(parent))
    }

    /// Диапазон узла целиком.
    pub fn span(&self, id: NodeId) -> Range<usize> {
        let node = self.node(id);
        node.start as usize..node.end as usize
    }

    /// Диапазон содержимого элемента. `None` для пустого тега `<a/>`.
    pub fn inner(&self, id: NodeId) -> Option<Range<usize>> {
        let node = self.node(id);
        (!self.is_self_closed(id)).then_some(node.open_end as usize..node.close_start as usize)
    }

    /// Диапазон открывающего тега.
    pub fn open_tag(&self, id: NodeId) -> Range<usize> {
        let node = self.node(id);
        node.start as usize..node.open_end as usize
    }

    pub fn is_self_closed(&self, id: NodeId) -> bool {
        let node = self.node(id);
        node.kind == NodeKind::Element && node.open_end == node.end
    }

    pub fn raw(&self, id: NodeId) -> &str {
        &self.source[self.span(id)]
    }

    /// Имя элемента вместе с префиксом, как в файле.
    pub fn qualified_name(&self, id: NodeId) -> &str {
        let node = self.node(id);
        if node.kind != NodeKind::Element {
            return "";
        }
        let tag = &self.source[node.start as usize + 1..node.open_end as usize];
        let end = tag
            .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
            .unwrap_or(tag.len());
        &tag[..end]
    }

    /// Префикс элемента с двоеточием или пустая строка.
    pub fn prefix(&self, id: NodeId) -> &str {
        let name = self.qualified_name(id);
        name.find(':').map_or("", |at| &name[..=at])
    }

    pub fn local_name(&self, id: NodeId) -> &str {
        let name = self.qualified_name(id);
        name.find(':').map_or(name, |at| &name[at + 1..])
    }

    /// Пространство имён в виде Transitional.
    pub fn namespace(&self, id: NodeId) -> &str {
        &self.namespaces[self.node(id).namespace as usize]
    }

    pub fn is(&self, id: NodeId, namespace: &str, local: &str) -> bool {
        self.node(id).kind == NodeKind::Element
            && self.local_name(id) == local
            && self.namespace(id) == namespace
    }

    pub fn children(&self, id: NodeId) -> Children<'_> {
        Children {
            tree: self,
            next: self.node(id).first,
        }
    }

    pub fn elements(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        self.children(id)
            .filter(|child| self.kind(*child) == NodeKind::Element)
    }

    pub fn child(&self, id: NodeId, namespace: &str, local: &str) -> Option<NodeId> {
        self.elements(id)
            .find(|child| self.is(*child, namespace, local))
    }

    pub fn children_named<'a>(
        &'a self,
        id: NodeId,
        namespace: &'a str,
        local: &'a str,
    ) -> impl Iterator<Item = NodeId> + 'a {
        self.elements(id)
            .filter(move |child| self.is(*child, namespace, local))
    }

    /// Спускается по цепочке имён в одном пространстве.
    pub fn path(&self, id: NodeId, namespace: &str, names: &[&str]) -> Option<NodeId> {
        names
            .iter()
            .try_fold(id, |node, name| self.child(node, namespace, name))
    }

    /// Обходит потомков в порядке документа, не включая сам узел.
    pub fn descendants(&self, id: NodeId) -> impl Iterator<Item = NodeId> + '_ {
        let end = self.node(id).end;
        (id.0 + 1..self.nodes.len() as u32)
            .take_while(move |index| self.nodes[*index as usize].start < end)
            .map(NodeId)
    }

    pub fn descendants_named<'a>(
        &'a self,
        id: NodeId,
        namespace: &'a str,
        local: &'a str,
    ) -> impl Iterator<Item = NodeId> + 'a {
        self.descendants(id)
            .filter(move |node| self.is(*node, namespace, local))
    }

    /// Текст элемента со всеми вложенными текстовыми узлами.
    pub fn text(&self, id: NodeId) -> String {
        let mut output = String::new();
        if self.kind(id) == NodeKind::Element {
            for node in self.descendants(id) {
                self.push_text(node, &mut output);
            }
        } else {
            self.push_text(id, &mut output);
        }
        output
    }

    fn push_text(&self, id: NodeId, output: &mut String) {
        let raw = self.raw(id);
        match self.kind(id) {
            NodeKind::Text => push_normalized(raw, output),
            NodeKind::CData => push_normalized(
                raw.strip_prefix("<![CDATA[")
                    .and_then(|text| text.strip_suffix("]]>"))
                    .unwrap_or(raw),
                output,
            ),
            NodeKind::Reference => {
                if let Some(symbol) = resolve_reference(raw) {
                    output.push(symbol);
                } else {
                    output.push_str(raw);
                }
            }
            NodeKind::Element | NodeKind::Other => {}
        }
    }

    pub fn attributes(&self, id: NodeId) -> Vec<Attribute<'_>> {
        let node = self.node(id);
        if node.kind != NodeKind::Element {
            return Vec::new();
        }
        let base = node.start as usize;
        let tag = &self.source[base..node.open_end as usize];
        let mut output = Vec::new();
        let mut position = 1 + self.qualified_name(id).len();
        while let Some(found) = next_attribute(tag, position) {
            position = found.full.end;
            let name = &tag[found.name.clone()];
            let (prefix, local) = name.split_once(':').unwrap_or(("", name));
            if prefix == "xmlns" || name == "xmlns" {
                continue;
            }
            let namespace = if prefix.is_empty() {
                0
            } else {
                self.lookup(node.scope, prefix).unwrap_or(0)
            };
            output.push(Attribute {
                namespace: &self.namespaces[namespace as usize],
                local,
                value: unescape(&tag[found.value.clone()]),
                value_range: base + found.value.start..base + found.value.end,
                full_range: base + found.full.start..base + found.full.end,
            });
        }
        output
    }

    /// Значение атрибута без пространства имён.
    pub fn attribute(&self, id: NodeId, local: &str) -> Option<Cow<'_, str>> {
        self.attribute_ns(id, "", local)
    }

    pub fn attribute_ns(&self, id: NodeId, namespace: &str, local: &str) -> Option<Cow<'_, str>> {
        self.attributes(id)
            .into_iter()
            .find(|attribute| attribute.local == local && attribute.namespace == namespace)
            .map(|attribute| attribute.value)
    }

    /// Префиксы, доступные в узле, и их пространства. Ближние объявления
    /// закрывают дальние.
    pub fn declared(&self, id: NodeId) -> Vec<(&str, &str)> {
        let mut output: Vec<(&str, &str)> = Vec::new();
        let mut scope = Some(self.node(id).scope);
        while let Some(index) = scope {
            let current = &self.scopes[index as usize];
            for (prefix, uri) in &current.declarations {
                if !output.iter().any(|(known, _)| known == prefix) {
                    output.push((prefix, &self.namespaces[*uri as usize]));
                }
            }
            scope = current.parent;
        }
        output
    }

    /// Префикс с двоеточием, под которым пространство доступно в узле.
    pub fn prefix_for(&self, id: NodeId, namespace: &str) -> Option<String> {
        let mut scope = Some(self.node(id).scope);
        let mut hidden: Vec<&str> = Vec::new();
        while let Some(index) = scope {
            let current = &self.scopes[index as usize];
            for (prefix, uri) in &current.declarations {
                if hidden.contains(&prefix.as_str()) {
                    continue;
                }
                if self.namespaces[*uri as usize] == namespace {
                    return Some(if prefix.is_empty() {
                        String::new()
                    } else {
                        format!("{prefix}:")
                    });
                }
                hidden.push(prefix);
            }
            scope = current.parent;
        }
        None
    }

    pub(super) fn lookup(&self, scope: u32, prefix: &str) -> Option<u32> {
        let mut scope = Some(scope);
        while let Some(index) = scope {
            let current = &self.scopes[index as usize];
            if let Some((_, uri)) = current.declarations.iter().find(|(name, _)| name == prefix) {
                return Some(*uri);
            }
            scope = current.parent;
        }
        None
    }

    pub(super) fn intern(&mut self, uri: &str) -> u32 {
        let uri = normalize_namespace(uri);
        let found = self.namespaces.iter().position(|known| known == uri);
        found.unwrap_or_else(|| {
            self.namespaces.push(uri.to_owned());
            self.namespaces.len() - 1
        }) as u32
    }
}

pub struct Children<'a> {
    tree: &'a XmlTree,
    next: u32,
}

impl Iterator for Children<'_> {
    type Item = NodeId;

    fn next(&mut self) -> Option<NodeId> {
        if self.next == NONE {
            return None;
        }
        let current = NodeId(self.next);
        self.next = self.tree.node(current).next;
        Some(current)
    }
}

pub(super) struct RawAttribute {
    pub name: Range<usize>,
    pub value: Range<usize>,
    pub full: Range<usize>,
}

/// Находит следующий атрибут в уже проверенном парсером открывающем теге.
pub(super) fn next_attribute(tag: &str, from: usize) -> Option<RawAttribute> {
    let bytes = tag.as_bytes();
    let skip = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_whitespace) {
            at += 1;
        }
        at
    };
    let start = skip(from);
    let mut end = start;
    while bytes
        .get(end)
        .is_some_and(|b| !b.is_ascii_whitespace() && !matches!(b, b'=' | b'/' | b'>'))
    {
        end += 1;
    }
    if end == start {
        return None;
    }
    let equals = skip(end);
    if bytes.get(equals) != Some(&b'=') {
        return None;
    }
    let quote_at = skip(equals + 1);
    let quote = *bytes.get(quote_at).filter(|b| matches!(b, b'"' | b'\''))?;
    let length = bytes[quote_at + 1..].iter().position(|b| *b == quote)?;
    let value = quote_at + 1..quote_at + 1 + length;
    Some(RawAttribute {
        name: start..end,
        full: from..value.end + 1,
        value,
    })
}

pub(super) fn unescape(raw: &str) -> Cow<'_, str> {
    if !raw.contains(['&', '\n', '\t', '\r']) {
        return Cow::Borrowed(raw);
    }
    let mut output = String::with_capacity(raw.len());
    let mut rest = raw;
    while let Some(at) = rest.find('&') {
        push_attribute_text(&rest[..at], &mut output);
        rest = &rest[at..];
        match rest.find(';') {
            Some(end) if resolve_reference(&rest[..=end]).is_some() => {
                output.extend(resolve_reference(&rest[..=end]));
                rest = &rest[end + 1..];
            }
            _ => {
                output.push('&');
                rest = &rest[1..];
            }
        }
    }
    push_attribute_text(rest, &mut output);
    Cow::Owned(output)
}

fn push_attribute_text(raw: &str, output: &mut String) {
    let mut symbols = raw.chars().peekable();
    while let Some(symbol) = symbols.next() {
        match symbol {
            '\r' => {
                symbols.next_if_eq(&'\n');
                output.push(' ');
            }
            '\n' | '\t' => output.push(' '),
            other => output.push(other),
        }
    }
}

/// XML требует читать CRLF и одиночный CR как перевод строки.
fn push_normalized(raw: &str, output: &mut String) {
    if !raw.contains('\r') {
        output.push_str(raw);
        return;
    }
    let mut symbols = raw.chars().peekable();
    while let Some(symbol) = symbols.next() {
        if symbol == '\r' {
            symbols.next_if_eq(&'\n');
            output.push('\n');
        } else {
            output.push(symbol);
        }
    }
}

fn resolve_reference(raw: &str) -> Option<char> {
    let name = raw.strip_prefix('&')?.strip_suffix(';')?;
    match name {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        _ => {
            let digits = name.strip_prefix('#')?;
            let code = match digits.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => digits.parse().ok()?,
            };
            char::from_u32(code).filter(|symbol| *symbol != '\0')
        }
    }
}
