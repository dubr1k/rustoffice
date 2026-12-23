//! Запись обсуждений. Меняются только затронутые записи, остальной XML частей
//! остаётся прежним.

use std::collections::{HashMap, HashSet};

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_opc::{Package, ns};
use ro_writer::{Comment, CommentId, Document, Remark};

use super::parts::{COMMENTS, EXTENDED, EXTENSIBLE, IDS, Part};
use super::read::{last_paragraph, nodes, paragraph_id, read};
use super::{COMPATIBILITY, WORD_2010, time};
use crate::DocxError;
use crate::read::attribute;

/// Номера `w:id`, под которыми обсуждения лежат в файле.
pub(crate) struct Written {
    /// Номера примечания и его ответов по порядку.
    pub threads: Vec<(CommentId, Vec<String>)>,
    /// Номера удалённых записей.
    pub removed: HashSet<String>,
}

/// Высказывание, которое появится в файле.
struct Added<'a> {
    remark: &'a Remark,
    /// Номер последнего абзаца. Он же служит постоянным номером.
    key: String,
}

pub(crate) fn prepare(
    package: &mut Package,
    main: &str,
    document: &Document,
) -> Result<Written, DocxError> {
    let known = read(package, main)?;
    let is_same = known.comments.len() == document.comments.len()
        && known
            .comments
            .iter()
            .zip(&document.comments)
            .all(|(a, b)| a.thread == b.thread);
    if is_same {
        let source = |remark: &Remark| Some(known.ids.get(remark.source?)?.clone());
        let threads = document.comments.iter().map(|comment| {
            let ids = comment.thread.remarks().filter_map(source).collect();
            (comment.thread.id(), ids)
        });
        return Ok(Written {
            threads: threads.collect(),
            removed: HashSet::new(),
        });
    }
    let part = COMMENTS.open(package, main)?;
    let tree = package.xml(&part)?;
    let mut writer = Writer::new(&tree, &package.xml(main)?, package, main)?;
    for (index, node) in writer.nodes.clone().into_iter().enumerate() {
        let old = known.comments.iter().flat_map(|c| c.thread.remarks());
        let old = old.into_iter().find(|old| old.source == Some(index));
        let mut new = document.comments.iter().flat_map(|c| c.thread.remarks());
        match (new.find(|new| new.source == Some(index)), old) {
            (None, _) => writer.remove(index, node),
            (Some(new), Some(old)) if new.text != old.text => {
                writer.rewrite(index, node, &new.text);
            }
            _ => {}
        }
    }
    let mut threads = Vec::new();
    let mut records = Vec::new();
    for comment in &document.comments {
        let before = known
            .comments
            .iter()
            .find(|old| old.thread.id() == comment.thread.id());
        threads.push(writer.thread(comment, before, &mut records));
    }
    let Writer {
        patch,
        added,
        keys,
        removed,
        ..
    } = writer;
    let gone: HashSet<String> = removed
        .iter()
        .filter_map(|index| keys[*index].clone())
        .collect();
    let removed = removed
        .iter()
        .filter_map(|index| known.ids.get(*index).cloned());
    let removed = removed.collect();
    package.patch(&part, patch)?;
    extend(package, main, &records, &gone)?;
    register(package, main, &added, &gone)?;
    Ok(Written { threads, removed })
}

/// Связь записи с обсуждением и отметка о решении.
struct Record {
    key: String,
    /// Номер самого примечания. У примечания его нет.
    parent: Option<String>,
    is_resolved: bool,
}

struct Writer<'a> {
    tree: &'a XmlTree,
    nodes: Vec<NodeId>,
    /// Номера последних абзацев записей. Новые номера добавляются сюда же.
    keys: Vec<Option<String>>,
    taken: HashSet<String>,
    next: u32,
    added: Vec<Added<'a>>,
    removed: Vec<usize>,
    patch: Patch,
    /// Объявлено ли расширение 2010 года в корне.
    has_extension: bool,
}

impl<'a> Writer<'a> {
    fn new(
        tree: &'a XmlTree,
        body: &XmlTree,
        package: &Package,
        main: &str,
    ) -> Result<Self, DocxError> {
        let nodes: Vec<NodeId> = nodes(tree).collect();
        let mut taken: HashSet<String> = [tree, body]
            .into_iter()
            .flat_map(|tree| {
                tree.descendants_named(tree.root(), ns::WORD, "p")
                    .filter_map(|node| tree.attribute_ns(node, WORD_2010, "paraId"))
            })
            .map(|id| id.to_ascii_uppercase())
            .collect();
        if let Some(name) = IDS.find(package, main)? {
            let ids = package.xml(&name)?;
            let all = ids.elements(ids.root());
            let all = all.filter_map(|node| ids.attribute_ns(node, IDS.namespace, "durableId"));
            taken.extend(all.map(|id| id.to_ascii_uppercase()));
        }
        let numbers = nodes
            .iter()
            .filter_map(|node| attribute(tree, *node, "id")?.parse::<u32>().ok());
        Ok(Self {
            keys: nodes.iter().map(|node| paragraph_id(tree, *node)).collect(),
            next: numbers.max().map_or(0, |last| last.saturating_add(1)),
            nodes,
            taken,
            tree,
            added: Vec::new(),
            removed: Vec::new(),
            patch: Patch::new(),
            has_extension: tree.prefix_for(tree.root(), WORD_2010).is_some(),
        })
    }

    /// Новый номер абзаца. Вычисляется из содержимого, случайных чисел нет.
    fn key(&mut self, seed: &[&str]) -> String {
        // FNV-1a. Старший бит в этих номерах запрещён.
        let bytes = seed.iter().flat_map(|part| part.bytes().chain([0]));
        let mut hash = bytes.fold(0x811C_9DC5_u32, |hash, byte| {
            (hash ^ u32::from(byte)).wrapping_mul(0x0100_0193)
        });
        loop {
            let key = format!("{:08X}", (hash & 0x7FFF_FFFF).clamp(1, 0x7FFF_FFFE));
            if self.taken.insert(key.clone()) {
                return key;
            }
            hash = hash.wrapping_add(1);
        }
    }

    /// Префикс расширения. Без него корень получает объявление и просьбу
    /// пропускать неизвестное старым программам.
    fn extension(&mut self) -> String {
        let (tree, root) = (self.tree, self.tree.root());
        if let Some(prefix) = tree.prefix_for(root, WORD_2010) {
            return prefix;
        }
        if !self.has_extension {
            self.has_extension = true;
            let at = tree.span(root).start + 1 + tree.qualified_name(root).len();
            let mut xml = format!(" xmlns:w14=\"{WORD_2010}\"");
            let attributes = tree.attributes(root);
            let known = attributes
                .iter()
                .find(|known| known.local == "Ignorable" && known.namespace == COMPATIBILITY);
            match (known, tree.prefix_for(root, COMPATIBILITY)) {
                (Some(known), _) => self.patch.insert(known.value_range.end, " w14"),
                (None, Some(mc)) => xml.push_str(&format!(" {mc}Ignorable=\"w14\"")),
                (None, None) => {
                    xml.push_str(&format!(
                        " xmlns:mc=\"{COMPATIBILITY}\" mc:Ignorable=\"w14\""
                    ));
                }
            }
            self.patch.insert(at, xml);
        }
        "w14:".to_owned()
    }

    fn remove(&mut self, index: usize, node: NodeId) {
        self.patch.delete(self.tree.span(node));
        self.removed.push(index);
    }

    /// Заменяет текст записи. Знак примечания и вид первого абзаца остаются.
    fn rewrite(&mut self, index: usize, node: NodeId, text: &str) {
        let key = match self.keys[index].clone() {
            Some(key) => key,
            None => {
                let id = attribute(self.tree, node, "id").unwrap_or_default();
                self.key(&[&id, text])
            }
        };
        self.keys[index] = Some(key.clone());
        let tree = self.tree;
        let raw = |node: Option<NodeId>| node.map(|node| tree.raw(node)).unwrap_or_default();
        let first = tree.child(node, ns::WORD, "p");
        let runs = first.map(|first| tree.children_named(first, ns::WORD, "r").collect());
        let runs: Vec<NodeId> = runs.unwrap_or_default();
        let holds = |name: &'static str| {
            let mut runs = runs.iter();
            runs.find(|run| tree.child(**run, ns::WORD, name).is_some())
                .copied()
        };
        let look = Look {
            paragraph: raw(first.and_then(|first| tree.child(first, ns::WORD, "pPr"))),
            mark: raw(holds("annotationRef")),
            text: raw(holds("t").and_then(|run| tree.child(run, ns::WORD, "rPr"))),
        };
        let w14 = self.extension();
        let body = body(tree.prefix(node), &w14, &look, &key, text);
        match tree.inner(node) {
            Some(inner) => self.patch.replace(inner, body),
            None => {
                let xml = crate::write::expand(tree, node, &body);
                self.patch.replace(tree.span(node), xml);
            }
        }
    }

    /// Номер абзаца существующей записи. Записи без номера он добавляется:
    /// иначе на неё не сослаться.
    fn known_key(&mut self, remark: &Remark, index: usize) -> String {
        if let Some(key) = &self.keys[index] {
            return key.clone();
        }
        let (tree, node) = (self.tree, self.nodes[index]);
        let Some(last) = last_paragraph(tree, node) else {
            self.rewrite(index, node, &remark.text);
            return self.keys[index].clone().unwrap_or_default();
        };
        let id = attribute(tree, node, "id").unwrap_or_default();
        let key = self.key(&[&id, &remark.text]);
        let w14 = self.extension();
        let at = tree.span(last).start + 1 + tree.qualified_name(last).len();
        self.patch.insert(at, format!(" {w14}paraId=\"{key}\""));
        self.keys[index] = Some(key.clone());
        key
    }

    /// Дописывает новые высказывания и собирает связи обсуждения.
    fn thread(
        &mut self,
        comment: &'a Comment,
        before: Option<&Comment>,
        records: &mut Vec<Record>,
    ) -> (CommentId, Vec<String>) {
        let thread = &comment.thread;
        let is_changed = before.is_none_or(|before| {
            before.thread.is_resolved != thread.is_resolved
                || before.thread.replies.len() != thread.replies.len()
                || thread.replies.iter().any(|reply| reply.source.is_none())
        });
        let mut ids = Vec::new();
        let mut root = None;
        for remark in thread.remarks() {
            let known = remark.source.filter(|index| *index < self.nodes.len());
            let key = match known {
                Some(index) => {
                    ids.extend(attribute(self.tree, self.nodes[index], "id"));
                    if !is_changed {
                        continue;
                    }
                    self.known_key(remark, index)
                }
                None => {
                    let (id, key) = self.add(remark);
                    ids.push(id);
                    key
                }
            };
            records.push(Record {
                key: key.clone(),
                parent: root.clone(),
                is_resolved: thread.is_resolved,
            });
            root.get_or_insert(key);
        }
        (thread.id(), ids)
    }

    fn add(&mut self, remark: &'a Remark) -> (String, String) {
        let id = self.next.to_string();
        self.next = self.next.saturating_add(1);
        let signature = &remark.signature;
        let key = self.key(&[&signature.author, &signature.created, &remark.text, &id]);
        let w14 = self.extension();
        let tree = self.tree;
        let p = tree.prefix(tree.root());
        let (date, _) = time::write(&signature.created);
        let date = date.map(|date| format!(" {p}date=\"{date}\""));
        let initials: String = signature
            .author
            .split_whitespace()
            .filter_map(|word| word.chars().next())
            .take(3)
            .collect();
        let look = Look {
            paragraph: "",
            mark: &format!("<{p}r><{p}annotationRef/></{p}r>"),
            text: "",
        };
        let xml = format!(
            "<{p}comment {p}id=\"{id}\" {p}author=\"{}\"{} {p}initials=\"{}\">{}</{p}comment>",
            escape_attribute(&signature.author),
            date.unwrap_or_default(),
            escape_attribute(&initials),
            body(p, &w14, &look, &key, &remark.text)
        );
        append(tree, &xml, &mut self.patch);
        self.added.push(Added {
            remark,
            key: key.clone(),
        });
        (id, key)
    }
}

/// Вид записи, который сохраняется при замене текста.
struct Look<'a> {
    paragraph: &'a str,
    mark: &'a str,
    text: &'a str,
}

/// Абзацы записи. Номер получает последний: по нему её находят.
fn body(p: &str, w14: &str, look: &Look<'_>, key: &str, text: &str) -> String {
    let lines: Vec<&str> = text.split('\n').collect();
    let last = lines.len() - 1;
    let line = |(index, line): (usize, &&str)| {
        let id = match index == last {
            true => format!(" {w14}paraId=\"{key}\""),
            false => String::new(),
        };
        let mark = if index == 0 { look.mark } else { "" };
        let pieces: Vec<String> = line
            .split('\t')
            .map(|piece| match piece {
                "" => String::new(),
                piece => format!("<{p}t xml:space=\"preserve\">{}</{p}t>", escape_text(piece)),
            })
            .collect();
        format!(
            "<{p}p{id}>{}{mark}<{p}r>{}{}</{p}r></{p}p>",
            look.paragraph,
            look.text,
            pieces.join(&format!("<{p}tab/>"))
        )
    };
    lines.iter().enumerate().map(line).collect()
}

/// Дописывает XML последним в корень части.
fn append(tree: &XmlTree, xml: &str, patch: &mut Patch) {
    let root = tree.root();
    match tree.inner(root) {
        Some(inner) => patch.insert(inner.end, xml),
        None => patch.replace(tree.span(root), crate::write::expand(tree, root, xml)),
    }
}

/// Префикс пространства части.
fn prefix(tree: &XmlTree, part: &Part) -> String {
    let known = tree.prefix_for(tree.root(), part.namespace);
    known.unwrap_or_else(|| tree.prefix(tree.root()).to_owned())
}

/// Записи части по значению ключа.
fn find(tree: &XmlTree, part: &Part, key: &str) -> HashMap<String, NodeId> {
    let records = tree.elements(tree.root()).filter_map(|node| {
        let key = tree.attribute_ns(node, part.namespace, key)?;
        Some((key.to_ascii_uppercase(), node))
    });
    records.collect()
}

/// Меняет или добавляет атрибут из пространства части.
fn set(tree: &XmlTree, part: &Part, node: NodeId, name: &str, value: &str, patch: &mut Patch) {
    let attributes = tree.attributes(node);
    let known = attributes
        .iter()
        .find(|known| known.local == name && known.namespace == part.namespace);
    match known {
        Some(known) if known.value.eq_ignore_ascii_case(value) => {}
        Some(known) => patch.replace(known.value_range.clone(), value),
        None => {
            let at = tree.span(node).start + 1 + tree.qualified_name(node).len();
            patch.insert(at, format!(" {}{name}=\"{value}\"", prefix(tree, part)));
        }
    }
}

/// Записывает связи ответов и отметки о решении.
fn extend(
    package: &mut Package,
    main: &str,
    records: &[Record],
    gone: &HashSet<String>,
) -> Result<(), DocxError> {
    let name = match EXTENDED.find(package, main)? {
        Some(name) => name,
        None if records.is_empty() => return Ok(()),
        None => EXTENDED.open(package, main)?,
    };
    let tree = package.xml(&name)?;
    let known = find(&tree, &EXTENDED, "paraId");
    let p = prefix(&tree, &EXTENDED);
    let mut patch = Patch::new();
    for key in gone {
        if let Some(node) = known.get(key) {
            patch.delete(tree.span(*node));
        }
    }
    let mut added = String::new();
    for record in records {
        let done = if record.is_resolved { "1" } else { "0" };
        match (known.get(&record.key), &record.parent) {
            (Some(node), parent) => {
                set(&tree, &EXTENDED, *node, "done", done, &mut patch);
                if let Some(parent) = parent {
                    set(&tree, &EXTENDED, *node, "paraIdParent", parent, &mut patch);
                }
            }
            (None, parent) => {
                let parent = parent.as_ref();
                let parent = parent.map(|parent| format!(" {p}paraIdParent=\"{parent}\""));
                added.push_str(&format!(
                    "<{p}commentEx {p}paraId=\"{}\"{} {p}done=\"{done}\"/>",
                    record.key,
                    parent.unwrap_or_default()
                ));
            }
        }
    }
    if !added.is_empty() {
        append(&tree, &added, &mut patch);
    }
    package.patch(&name, patch)?;
    Ok(())
}

/// Записывает постоянные номера и время по UTC. Без пояса время по UTC
/// неизвестно, и записи не нужны.
fn register(
    package: &mut Package,
    main: &str,
    added: &[Added<'_>],
    gone: &HashSet<String>,
) -> Result<(), DocxError> {
    let mut numbers = String::new();
    let mut times = String::new();
    let mut durable = HashSet::new();
    let known = IDS.find(package, main)?;
    let is_timed = |added: &&Added<'_>| time::write(&added.remark.signature.created).1.is_some();
    let timed: Vec<&Added<'_>> = added.iter().filter(is_timed).collect();
    if known.is_none() && timed.is_empty() {
        return Ok(());
    }
    let name = IDS.open(package, main)?;
    let tree = package.xml(&name)?;
    let p = prefix(&tree, &IDS);
    let mut patch = Patch::new();
    for (key, node) in find(&tree, &IDS, "paraId") {
        if gone.contains(&key) {
            patch.delete(tree.span(node));
            let id = tree.attribute_ns(node, IDS.namespace, "durableId");
            durable.extend(id.map(|id| id.to_ascii_uppercase()));
        }
    }
    for Added { key, .. } in &timed {
        numbers.push_str(&format!(
            "<{p}commentId {p}paraId=\"{key}\" {p}durableId=\"{key}\"/>"
        ));
    }
    if !numbers.is_empty() {
        append(&tree, &numbers, &mut patch);
    }
    package.patch(&name, patch)?;
    if timed.is_empty() && EXTENSIBLE.find(package, main)?.is_none() {
        return Ok(());
    }
    let name = EXTENSIBLE.open(package, main)?;
    let tree = package.xml(&name)?;
    let p = prefix(&tree, &EXTENSIBLE);
    let mut patch = Patch::new();
    for (key, node) in find(&tree, &EXTENSIBLE, "durableId") {
        if durable.contains(&key) {
            patch.delete(tree.span(node));
        }
    }
    for Added { key, remark, .. } in &timed {
        if let (_, Some(utc)) = time::write(&remark.signature.created) {
            times.push_str(&format!(
                "<{p}commentExtensible {p}durableId=\"{key}\" {p}dateUtc=\"{utc}\"/>"
            ));
        }
    }
    if !times.is_empty() {
        append(&tree, &times, &mut patch);
    }
    package.patch(&name, patch)?;
    Ok(())
}
