//! Записи диаграммы деревом: вложенность в потоке отмечают скобки.

use ro_codecs::bytes::Bytes;

use crate::ids::chart::{BEGIN, END};
use crate::record::Record;

/// Глубже описание диаграммы не вкладывают.
const MAX_DEPTH: usize = 32;

#[derive(Debug, Clone, Default)]
pub(super) struct Node {
    pub id: u16,
    pub data: Vec<u8>,
    pub children: Vec<Node>,
}

impl Node {
    pub fn input(&self) -> Bytes<'_> {
        Bytes::new(&self.data)
    }

    pub fn all(&self, id: u16) -> impl Iterator<Item = &Node> {
        self.children.iter().filter(move |node| node.id == id)
    }

    pub fn child(&self, id: u16) -> Option<&Node> {
        self.all(id).next()
    }
}

/// Собирает дерево по одной записи.
#[derive(Debug, Default)]
pub(super) struct Builder {
    /// Открытые узлы. Самый внешний — весь поток.
    open: Vec<Node>,
    skipped: usize,
}

impl Builder {
    pub fn new() -> Self {
        Self {
            open: vec![Node::default()],
            skipped: 0,
        }
    }

    pub fn push(&mut self, record: &Record) {
        match record.id {
            BEGIN if self.open.len() > MAX_DEPTH => self.skipped += 1,
            BEGIN => {
                let last = self.open.last_mut().and_then(|node| node.children.pop());
                self.open.push(last.unwrap_or_default());
            }
            END if self.skipped > 0 => self.skipped -= 1,
            END => self.close(),
            _ => {
                if let Some(node) = self.open.last_mut() {
                    node.children.push(Node {
                        id: record.id,
                        data: record.data.to_vec(),
                        children: Vec::new(),
                    });
                }
            }
        }
    }

    fn close(&mut self) {
        if self.open.len() > 1
            && let Some(done) = self.open.pop()
            && let Some(parent) = self.open.last_mut()
        {
            parent.children.push(done);
        }
    }

    pub fn finish(mut self) -> Node {
        while self.open.len() > 1 {
            self.close();
        }
        self.open.pop().unwrap_or_default()
    }
}
