use std::sync::Arc;

use quick_xml::Reader;
use quick_xml::events::Event;

use ro_i18n::Phrase;

use super::tree::{NONE, Node, NodeId, NodeKind, Scope, XmlTree, next_attribute, unescape};
use crate::{CodecError, Limits};

pub(super) fn parse(place: &str, bytes: &[u8], limits: &Limits) -> Result<XmlTree, CodecError> {
    let text = decode(place, bytes)?;
    let mut builder = Builder {
        tree: XmlTree {
            source: Arc::clone(&text),
            nodes: Vec::new(),
            scopes: vec![Scope {
                parent: None,
                declarations: vec![("xml".into(), 1)],
            }],
            namespaces: vec![String::new(), "http://www.w3.org/XML/1998/namespace".into()],
            root: NONE,
        },
        stack: Vec::new(),
        last_child: vec![NONE],
        place,
        limits,
    };
    let start = if text.starts_with('\u{FEFF}') { 3 } else { 0 };
    let mut reader = Reader::from_str(&text[start..]);
    reader.config_mut().allow_dangling_amp = false;
    loop {
        let from = start + position(&reader);
        let event = reader
            .read_event()
            .map_err(|error| CodecError::malformed(place, error))?;
        let to = start + position(&reader);
        match event {
            Event::Start(_) => builder.open(from, to, false)?,
            Event::Empty(_) => builder.open(from, to, true)?,
            Event::End(_) => builder.close(from, to),
            Event::Text(_) => builder.leaf(NodeKind::Text, from, to)?,
            Event::CData(_) => builder.leaf(NodeKind::CData, from, to)?,
            Event::GeneralRef(_) => builder.leaf(NodeKind::Reference, from, to)?,
            Event::Comment(_) | Event::PI(_) => builder.leaf(NodeKind::Other, from, to)?,
            Event::Decl(_) => {}
            Event::DocType(_) => {
                return Err(CodecError::unsupported(
                    Phrase::new("объявление DOCTYPE", "DOCTYPE declaration"),
                    place,
                ));
            }
            Event::Eof => break,
        }
    }
    if let Some(open) = builder.stack.last() {
        let name = builder.tree.qualified_name(NodeId(*open)).to_owned();
        return Err(CodecError::malformed(
            place,
            format!("element {name} is not closed"),
        ));
    }
    if builder.tree.root == NONE {
        return Err(CodecError::malformed(place, "no root element"));
    }
    Ok(builder.tree)
}

fn position(reader: &Reader<&[u8]>) -> usize {
    reader.buffer_position() as usize
}

fn decode(place: &str, bytes: &[u8]) -> Result<Arc<str>, CodecError> {
    if bytes.starts_with(&[0xFF, 0xFE]) || bytes.starts_with(&[0xFE, 0xFF]) {
        return Err(CodecError::unsupported(
            Phrase::new("кодировка UTF-16", "UTF-16 encoding"),
            place,
        ));
    }
    if bytes.len() >= NONE as usize {
        return Err(CodecError::Limit {
            what: Phrase::new("размер XML", "XML size"),
            limit: NONE as u64,
        });
    }
    std::str::from_utf8(bytes)
        .map(Arc::from)
        .map_err(|error| CodecError::malformed(place, format!("not UTF-8: {error}")))
}

struct Builder<'a> {
    tree: XmlTree,
    stack: Vec<u32>,
    /// Последний добавленный потомок на каждом уровне.
    last_child: Vec<u32>,
    place: &'a str,
    limits: &'a Limits,
}

impl Builder<'_> {
    fn push(&mut self, mut node: Node) -> Result<u32, CodecError> {
        if self.tree.nodes.len() >= self.limits.max_xml_nodes {
            return Err(CodecError::Limit {
                what: Phrase::new("число узлов XML", "XML node count"),
                limit: self.limits.max_xml_nodes as u64,
            });
        }
        let index = self.tree.nodes.len() as u32;
        node.parent = self.stack.last().copied().unwrap_or(NONE);
        let previous = self
            .last_child
            .last_mut()
            .expect("уровень корня есть всегда");
        if *previous != NONE {
            self.tree.nodes[*previous as usize].next = index;
        } else if node.parent != NONE {
            self.tree.nodes[node.parent as usize].first = index;
        }
        *previous = index;
        self.tree.nodes.push(node);
        Ok(index)
    }

    fn leaf(&mut self, kind: NodeKind, from: usize, to: usize) -> Result<(), CodecError> {
        if self.stack.is_empty() {
            // Пробелы и комментарии вне корня не несут содержимого документа.
            return Ok(());
        }
        self.push(Node {
            kind,
            parent: NONE,
            next: NONE,
            first: NONE,
            namespace: 0,
            scope: 0,
            start: from as u32,
            end: to as u32,
            open_end: to as u32,
            close_start: to as u32,
        })?;
        Ok(())
    }

    fn open(&mut self, from: usize, to: usize, empty: bool) -> Result<(), CodecError> {
        if self.stack.is_empty() && self.tree.root != NONE {
            return Err(CodecError::malformed(
                self.place,
                "more than one root element",
            ));
        }
        if self.stack.len() >= self.limits.max_xml_depth {
            return Err(CodecError::Limit {
                what: Phrase::new("вложенность XML", "XML depth"),
                limit: self.limits.max_xml_depth as u64,
            });
        }
        let outer = self
            .stack
            .last()
            .map_or(0, |parent| self.tree.nodes[*parent as usize].scope);
        let scope = self.declare(from, to, outer)?;
        let index = self.push(Node {
            kind: NodeKind::Element,
            parent: NONE,
            next: NONE,
            first: NONE,
            namespace: 0,
            scope,
            start: from as u32,
            end: to as u32,
            open_end: to as u32,
            close_start: to as u32,
        })?;
        let prefix = self
            .tree
            .prefix(NodeId(index))
            .trim_end_matches(':')
            .to_owned();
        let namespace = match self.tree.lookup(scope, &prefix) {
            Some(uri) => uri,
            None if prefix.is_empty() => 0,
            None => {
                return Err(CodecError::malformed(
                    self.place,
                    format!("undeclared prefix {prefix}"),
                ));
            }
        };
        self.tree.nodes[index as usize].namespace = namespace;
        if self.tree.root == NONE {
            self.tree.root = index;
        }
        if !empty {
            self.stack.push(index);
            self.last_child.push(NONE);
        }
        Ok(())
    }

    fn declare(&mut self, from: usize, to: usize, outer: u32) -> Result<u32, CodecError> {
        let source = Arc::clone(&self.tree.source);
        let tag = &source[from..to];
        let mut declarations = Vec::new();
        let mut seen: Vec<&str> = Vec::new();
        let mut at = tag
            .find(|c: char| c.is_ascii_whitespace() || c == '/' || c == '>')
            .filter(|at| *at > 1)
            .unwrap_or(tag.len());
        while let Some(found) = next_attribute(tag, at) {
            at = found.full.end;
            let name = &tag[found.name.clone()];
            if seen.contains(&name) {
                return Err(CodecError::malformed(
                    self.place,
                    format!("duplicate attribute {name}"),
                ));
            }
            seen.push(name);
            let prefix = match name.strip_prefix("xmlns") {
                Some("") => "",
                Some(rest) if rest.starts_with(':') => &rest[1..],
                _ => continue,
            };
            let uri = unescape(&tag[found.value.clone()]).into_owned();
            let id = self.tree.intern(&uri);
            declarations.push((prefix.to_owned(), id));
        }
        // Всё, что осталось в теге после атрибутов, должно быть его концом.
        let tail = tag[at..].trim_start();
        if !matches!(tail, ">" | "/>") {
            return Err(CodecError::malformed(
                self.place,
                format!("malformed attribute at byte {}", from + at),
            ));
        }
        if declarations.is_empty() {
            return Ok(outer);
        }
        self.tree.scopes.push(Scope {
            parent: Some(outer),
            declarations,
        });
        Ok(self.tree.scopes.len() as u32 - 1)
    }

    fn close(&mut self, from: usize, to: usize) {
        if let Some(index) = self.stack.pop() {
            let node = &mut self.tree.nodes[index as usize];
            node.close_start = from as u32;
            node.end = to as u32;
            self.last_child.pop();
        }
    }
}
