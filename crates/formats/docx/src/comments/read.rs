//! Чтение обсуждений без их мест в тексте.

use std::collections::HashMap;

use ro_codecs::xml::{NodeId, XmlTree};
use ro_opc::{Package, ns};
use ro_writer::{Comment, CommentId, Remark, Signature, Thread};

use super::parts::{COMMENTS, EXTENDED, EXTENSIBLE, IDS, Part};
use super::{WORD_2010, time};
use crate::DocxError;
use crate::read::attribute;

/// Обсуждения файла и записи, из которых они собраны.
#[derive(Default)]
pub(crate) struct Discussion {
    pub comments: Vec<Comment>,
    /// Номера `w:id` по порядку записей. На запись ссылается
    /// [`Remark::source`].
    pub ids: Vec<String>,
}

impl Discussion {
    /// Номер `w:id` самого примечания и номер обсуждения в модели.
    pub fn roots(&self) -> impl Iterator<Item = (&str, CommentId)> {
        self.comments.iter().filter_map(|comment| {
            let source = comment.thread.remark.source?;
            Some((self.ids.get(source)?.as_str(), comment.thread.id()))
        })
    }
}

/// Записи примечаний части в порядке файла.
pub(super) fn nodes(tree: &XmlTree) -> impl Iterator<Item = NodeId> + '_ {
    tree.children_named(tree.root(), ns::WORD, "comment")
        .filter(|node| attribute(tree, *node, "id").is_some())
}

/// Текст записи, по строке на абзац.
fn text(tree: &XmlTree, comment: NodeId) -> String {
    let mut output = String::new();
    for paragraph in tree.descendants_named(comment, ns::WORD, "p") {
        if !output.is_empty() {
            output.push('\n');
        }
        for run in tree.descendants_named(paragraph, ns::WORD, "r") {
            for piece in tree.elements(run) {
                if tree.namespace(piece) != ns::WORD {
                    continue;
                }
                match tree.local_name(piece) {
                    "t" => output.push_str(&tree.text(piece)),
                    "tab" => output.push('\t'),
                    "br" | "cr" => output.push('\n'),
                    _ => {}
                }
            }
        }
    }
    output.trim().to_owned()
}

/// Последний абзац записи: по нему её находят остальные части.
pub(super) fn last_paragraph(tree: &XmlTree, comment: NodeId) -> Option<NodeId> {
    tree.children_named(comment, ns::WORD, "p").last()
}

/// Номер последнего абзаца записи.
pub(super) fn paragraph_id(tree: &XmlTree, comment: NodeId) -> Option<String> {
    let last = last_paragraph(tree, comment)?;
    let id = tree.attribute_ns(last, WORD_2010, "paraId")?;
    Some(id.to_ascii_uppercase())
}

/// Записи дополнительной части по значению ключа.
fn table(
    package: &Package,
    main: &str,
    part: &Part,
    key: &str,
    values: [&str; 2],
) -> Result<HashMap<String, [Option<String>; 2]>, DocxError> {
    let Some(name) = part.find(package, main)? else {
        return Ok(HashMap::new());
    };
    let tree = package.xml(&name)?;
    let value = |node, name| {
        let value = tree.attribute_ns(node, part.namespace, name);
        value.map(|value| value.into_owned())
    };
    let records = tree.elements(tree.root()).filter_map(|node| {
        let key = value(node, key)?.to_ascii_uppercase();
        Some((key, values.map(|name| value(node, name))))
    });
    Ok(records.collect())
}

pub(crate) fn read(package: &Package, main: &str) -> Result<Discussion, DocxError> {
    let Some(name) = COMMENTS.find(package, main)? else {
        return Ok(Discussion::default());
    };
    let tree = package.xml(&name)?;
    let extended = table(package, main, &EXTENDED, "paraId", ["paraIdParent", "done"])?;
    let durable = table(package, main, &IDS, "paraId", ["durableId", ""])?;
    let times = table(package, main, &EXTENSIBLE, "durableId", ["dateUtc", ""])?;
    let nodes: Vec<NodeId> = nodes(&tree).collect();
    let keys: Vec<Option<String>> = nodes
        .iter()
        .map(|node| paragraph_id(&tree, *node))
        .collect();
    let mut places: HashMap<&str, usize> = HashMap::new();
    for (index, key) in keys.iter().enumerate() {
        if let Some(key) = key {
            places.entry(key).or_insert(index);
        }
    }
    let known = |index: usize| extended.get(keys[index].as_ref()?);
    let parent = |index: usize| {
        let key = known(index)?[0].as_ref()?.to_ascii_uppercase();
        places.get(key.as_str()).copied()
    };
    // Ответ на ответ относится к тому же обсуждению. Замкнутая цепочка из
    // испорченного файла обрывается сама.
    let root = |index: usize| {
        let mut at = index;
        for _ in 0..nodes.len() {
            match parent(at) {
                Some(next) if next != at => at = next,
                _ => return at,
            }
        }
        index
    };
    let mut threads: Vec<(usize, Thread)> = Vec::new();
    let mut answers = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let utc = keys[index]
            .as_ref()
            .and_then(|key| durable.get(key)?[0].as_ref())
            .and_then(|key| times.get(&key.to_ascii_uppercase())?[0].as_deref());
        let date = attribute(&tree, *node, "date").unwrap_or_default();
        let remark = Remark {
            source: Some(index),
            signature: Signature {
                author: attribute(&tree, *node, "author").unwrap_or_default(),
                created: time::read(&date, utc),
            },
            text: text(&tree, *node),
            ..Remark::default()
        };
        match root(index) {
            root if root == index => {
                let done = known(index).and_then(|known| known[1].as_deref());
                let thread = Thread {
                    is_resolved: done.is_some_and(|done| crate::read::is_on(Some(done))),
                    ..Thread::new(remark)
                };
                threads.push((index, thread));
            }
            root => answers.push((root, remark)),
        }
    }
    for (root, remark) in answers {
        if let Some((_, thread)) = threads.iter_mut().find(|(index, _)| *index == root) {
            thread.replies.push(remark);
        }
    }
    let mut next = 0;
    for remark in threads
        .iter_mut()
        .flat_map(|(_, thread)| thread.remarks_mut())
    {
        next += 1;
        remark.id = CommentId(next);
    }
    let ids = nodes
        .iter()
        .filter_map(|node| attribute(&tree, *node, "id"));
    Ok(Discussion {
        ids: ids.collect(),
        comments: threads
            .into_iter()
            .map(|(_, thread)| Comment {
                thread,
                paragraph: None,
            })
            .collect(),
    })
}
