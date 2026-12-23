//! Дерево составного файла.

use std::sync::Arc;

/// Вид объекта: по нему Windows узнаёт программу.
pub type Class = [u8; 16];

/// Папка составного файла.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Storage {
    pub class: Class,
    /// В порядке файла. Имена не различаются регистром.
    entries: Vec<(String, Node)>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Node {
    Storage(Storage),
    Stream(Arc<[u8]>),
}

/// Регистр в именах не различается, как в самом формате.
fn is_same(one: &str, other: &str) -> bool {
    let fold = |name: &str| -> Vec<char> { name.chars().flat_map(char::to_uppercase).collect() };
    one == other || fold(one) == fold(other)
}

/// Первое имя пути и остаток.
fn split(path: &str) -> (&str, Option<&str>) {
    match path.split_once('/') {
        Some((name, rest)) => (name, Some(rest)),
        None => (path, None),
    }
}

impl Storage {
    /// Пустая папка с этим видом объекта.
    pub fn new(class: Class) -> Self {
        Self {
            class,
            entries: Vec::new(),
        }
    }

    pub fn entries(&self) -> impl Iterator<Item = (&str, &Node)> {
        self.entries.iter().map(|(name, node)| (&**name, node))
    }

    /// Узел по пути: имена через `/`.
    pub fn get(&self, path: &str) -> Option<&Node> {
        let (name, rest) = split(path);
        let mut entries = self.entries.iter();
        let (_, node) = entries.find(|(own, _)| is_same(own, name))?;
        match (node, rest) {
            (_, None) => Some(node),
            (Node::Storage(storage), Some(rest)) => storage.get(rest),
            (Node::Stream(_), Some(_)) => None,
        }
    }

    pub fn stream(&self, path: &str) -> Option<&Arc<[u8]>> {
        match self.get(path)? {
            Node::Stream(bytes) => Some(bytes),
            Node::Storage(_) => None,
        }
    }

    pub fn storage(&self, path: &str) -> Option<&Storage> {
        match self.get(path)? {
            Node::Storage(storage) => Some(storage),
            Node::Stream(_) => None,
        }
    }

    /// Ставит узел на место прежнего или в конец. Недостающие папки
    /// создаются, поток на месте папки заменяется.
    pub fn set(&mut self, path: &str, node: Node) {
        let (name, rest) = split(path);
        let mut entries = self.entries.iter();
        let place = match entries.position(|(own, _)| is_same(own, name)) {
            Some(place) => place,
            None => {
                let empty = Node::Storage(Storage::default());
                self.entries.push((name.to_owned(), empty));
                self.entries.len() - 1
            }
        };
        let own = &mut self.entries[place].1;
        let Some(rest) = rest else {
            *own = node;
            return;
        };
        if let Node::Stream(_) = own {
            *own = Node::Storage(Storage::default());
        }
        if let Node::Storage(storage) = own {
            storage.set(rest, node);
        }
    }

    pub fn set_stream(&mut self, path: &str, bytes: impl Into<Arc<[u8]>>) {
        self.set(path, Node::Stream(bytes.into()));
    }

    /// Убирает узел вместе с содержимым.
    pub fn remove(&mut self, path: &str) -> Option<Node> {
        let (name, rest) = split(path);
        let mut entries = self.entries.iter();
        let place = entries.position(|(own, _)| is_same(own, name))?;
        match (rest, &mut self.entries[place].1) {
            (None, _) => Some(self.entries.remove(place).1),
            (Some(rest), Node::Storage(storage)) => storage.remove(rest),
            (Some(_), Node::Stream(_)) => None,
        }
    }
}
