//! Примечания листа. Обсуждения лежат в своей части, а в прежней части у них
//! есть заглушка для старых версий Excel.

use std::collections::HashMap;

use ro_calc::Cell;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_comments::{CommentId, Remark, Signature, Thread};
use ro_opc::{Package, ns};
use ro_sheets::SheetComment;

use super::{flag, related};
use crate::XlsxError;
use crate::text::decode;

/// Автор заглушки: за ним идёт номер обсуждения.
pub(crate) const PLACEHOLDER: &str = "tc=";

/// Имена авторов обсуждений по их номерам.
pub(crate) type People = HashMap<String, String>;

pub(crate) fn people(package: &Package, main: &str) -> Result<People, XlsxError> {
    let Some(tree) = related(package, main, "person")? else {
        return Ok(People::new());
    };
    let known = tree.elements(tree.root()).filter_map(|node| {
        let name = tree.attribute(node, "displayName").unwrap_or_default();
        Some((tree.attribute(node, "id")?.into_owned(), name.into_owned()))
    });
    Ok(known.collect())
}

/// Внутренние части листа с этим видом отношения.
pub(crate) fn parts(package: &Package, sheet: &str, kind: &str) -> Result<Vec<String>, XlsxError> {
    let known = package.relationships(sheet)?.into_iter();
    let known = known.filter(|known| known.is_kind(kind) && !known.is_external());
    let known = known.map(|known| known.target);
    Ok(known.filter(|part| package.contains(part)).collect())
}

pub(crate) fn cell(tree: &XmlTree, node: NodeId) -> Option<Cell> {
    Cell::parse(&tree.attribute(node, "ref")?)
}

/// Записи прежней части по порядку.
pub(crate) fn note_nodes(tree: &XmlTree) -> Vec<NodeId> {
    let list = tree.child(tree.root(), ns::SHEET, "commentList");
    let nodes = list
        .into_iter()
        .flat_map(|list| tree.children_named(list, ns::SHEET, "comment"));
    nodes.collect()
}

/// Записи части обсуждений по порядку.
pub(crate) fn thread_nodes(tree: &XmlTree) -> Vec<NodeId> {
    let nodes = tree.elements(tree.root());
    nodes
        .filter(|node| tree.local_name(*node) == "threadedComment")
        .collect()
}

fn lines(text: &str) -> String {
    decode(text).replace("\r\n", "\n").replace('\r', "\n")
}

/// Время в файле записано по UTC без пояса.
pub(crate) fn created(text: &str) -> String {
    let time = text.split_once('T').map_or("", |(_, time)| time);
    match time.is_empty() || time.contains(['Z', '+', '-']) {
        true => text.to_owned(),
        false => format!("{text}Z"),
    }
}

/// Обсуждения части вместе с узлами высказываний.
pub(crate) fn threads(tree: &XmlTree, people: &People) -> Vec<(SheetComment, Vec<NodeId>)> {
    let mut output: Vec<(SheetComment, Vec<NodeId>)> = Vec::new();
    // Каждое высказывание указывает на примечание, с которого всё началось.
    let mut roots: HashMap<String, usize> = HashMap::new();
    for node in thread_nodes(tree) {
        let read = |name| tree.attribute(node, name).unwrap_or_default().into_owned();
        let mut inside = tree.elements(node);
        let text = inside.find(|node| tree.local_name(*node) == "text");
        let remark = Remark {
            signature: Signature {
                author: people.get(&read("personId")).cloned().unwrap_or_default(),
                created: created(&read("dT")),
            },
            text: text.map(|node| lines(&tree.text(node))).unwrap_or_default(),
            ..Remark::default()
        };
        if let Some(at) = roots.get(&read("parentId")).copied() {
            output[at].0.thread.replies.push(remark);
            output[at].1.push(node);
            roots.insert(read("id"), at);
            continue;
        }
        let Some(cell) = cell(tree, node) else {
            continue;
        };
        roots.insert(read("id"), output.len());
        let thread = Thread {
            is_resolved: flag(tree, node, "done") == Some(true),
            ..Thread::new(remark)
        };
        let comment = SheetComment {
            cell,
            thread,
            is_note: false,
        };
        output.push((comment, vec![node]));
    }
    output
}

fn note(tree: &XmlTree, node: NodeId) -> Option<SheetComment> {
    let authors = tree.child(tree.root(), ns::SHEET, "authors");
    let index = super::number::<usize>(tree, node, "authorId");
    let author = authors.zip(index).and_then(|(list, index)| {
        let author = tree.children_named(list, ns::SHEET, "author").nth(index)?;
        Some(decode(&tree.text(author)).into_owned())
    });
    let body = tree.child(node, ns::SHEET, "text");
    // Подписи над иероглифами лежат рядом с текстом и в него не входят.
    let text: String = body
        .into_iter()
        .flat_map(|body| tree.elements(body))
        .filter_map(|part| match tree.local_name(part) {
            "t" => Some(part),
            "r" => tree.child(part, ns::SHEET, "t"),
            _ => None,
        })
        .map(|part| tree.text(part))
        .collect();
    Some(SheetComment {
        cell: cell(tree, node)?,
        thread: Thread::new(Remark {
            signature: Signature {
                author: author.unwrap_or_default(),
                created: String::new(),
            },
            text: lines(&text),
            ..Remark::default()
        }),
        is_note: true,
    })
}

/// Примечания листа построчно. `next` — номер, с которого идёт счёт.
pub(crate) fn read(
    package: &Package,
    sheet: &str,
    people: &People,
    next: &mut u32,
) -> Result<Vec<SheetComment>, XlsxError> {
    let mut output = Vec::new();
    for part in parts(package, sheet, "threadedComment")? {
        let found = threads(&package.xml(&part)?, people);
        output.extend(found.into_iter().map(|(comment, _)| comment));
    }
    for part in parts(package, sheet, "comments")? {
        let tree = package.xml(&part)?;
        let notes = note_nodes(&tree).into_iter();
        for comment in notes.filter_map(|node| note(&tree, node)) {
            let author = &comment.thread.remark.signature.author;
            let is_copy = author.starts_with(PLACEHOLDER)
                && output
                    .iter()
                    .any(|known: &SheetComment| !known.is_note && known.cell == comment.cell);
            if !is_copy {
                output.push(comment);
            }
        }
    }
    output.sort_by_key(|comment| (comment.cell.row, comment.cell.column));
    for remark in output.iter_mut().flat_map(|c| c.thread.remarks_mut()) {
        *next += 1;
        remark.id = CommentId(*next);
    }
    Ok(output)
}
