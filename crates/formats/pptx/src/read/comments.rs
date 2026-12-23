//! Примечания слайдов: нынешние обсуждения PowerPoint и прежний вид, который
//! пишут старые версии и другие программы.

use std::collections::HashMap;

use ro_codecs::Moment;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_drawing::look::Context;
use ro_opc::{Package, Relationship, ns};
use ro_slides::{Comment, CommentId, LINE_BREAK, Remark, Shape, ShapeId, Signature, Thread};

use super::links::Links;
use super::text::paragraphs;
use super::{number, related, target};
use crate::PptxError;

/// Отношение слайда к нынешним примечаниям.
pub(crate) const MODERN: &str =
    "http://schemas.microsoft.com/office/2018/10/relationships/comments";
/// Элементы нынешних примечаний и их авторов.
pub(crate) const THREAD: &str = "http://schemas.microsoft.com/office/powerpoint/2018/8/main";
/// Ответы в прежних примечаниях.
pub(crate) const LATER: &str = "http://schemas.microsoft.com/office/powerpoint/2012/main";

/// Прежние примечания считают место в 1/576 дюйма.
pub(crate) const UNIT: (i64, i64) = (3175, 2);

/// Имена авторов по идентификаторам из файла.
pub(super) struct Authors(HashMap<String, String>);

impl Authors {
    pub fn read(package: &Package, main: &str) -> Result<Self, PptxError> {
        let mut known = HashMap::new();
        for kind in ["authors", "commentAuthors"] {
            let Some(part) = related(package, main, kind)? else {
                continue;
            };
            let tree = package.xml(&part)?;
            for node in tree.elements(tree.root()) {
                let read = |name| tree.attribute(node, name).map(|value| value.into_owned());
                if let (Some(id), Some(name)) = (read("id"), read("name")) {
                    known.insert(id.to_uppercase(), name);
                }
            }
        }
        Ok(Self(known))
    }

    fn name(&self, tree: &XmlTree, node: NodeId) -> String {
        let id = tree.attribute(node, "authorId").unwrap_or_default();
        self.0.get(&id.to_uppercase()).cloned().unwrap_or_default()
    }
}

/// Часть с примечаниями слайда и признак прежнего вида.
pub(crate) fn part(package: &Package, relationships: &[Relationship]) -> Option<(String, bool)> {
    let known = relationships
        .iter()
        .find(|known| known.is_kind("comments"))?;
    let part = target(package, relationships, &known.id)?;
    Some((part, known.kind != MODERN))
}

/// Примечания по порядку файла. У слайда без них список пуст.
pub(super) fn read(
    package: &Package,
    relationships: &[Relationship],
    authors: &Authors,
    shapes: &[Shape],
) -> Result<Vec<Comment>, PptxError> {
    let Some((part, is_old)) = part(package, relationships) else {
        return Ok(Vec::new());
    };
    let tree = package.xml(&part)?;
    let mut comments = match is_old {
        true => old(&tree, authors),
        false => modern(&tree, authors, shapes),
    };
    let mut next = 0;
    for comment in &mut comments {
        for remark in comment.thread.remarks_mut() {
            next += 1;
            remark.id = CommentId(next);
        }
    }
    Ok(comments)
}

/// Узлы примечаний части в порядке файла.
pub(crate) fn nodes(tree: &XmlTree, is_old: bool) -> Vec<NodeId> {
    let space = if is_old { ns::SLIDE } else { THREAD };
    tree.children_named(tree.root(), space, "cm").collect()
}

/// Узлы ответов нынешнего примечания.
pub(crate) fn replies(tree: &XmlTree, comment: NodeId) -> Vec<NodeId> {
    let list = tree.child(comment, THREAD, "replyLst");
    let all = list.map(|list| tree.children_named(list, THREAD, "reply").collect());
    all.unwrap_or_default()
}

fn modern(tree: &XmlTree, authors: &Authors, shapes: &[Shape]) -> Vec<Comment> {
    let context = Context::new(tree, &|_| None);
    let remark = |node: NodeId, index: usize| {
        let body = tree.child(node, THREAD, "txBody");
        let lines = body.map(|body| paragraphs(&context, body, Links::NONE));
        let lines: Vec<String> = lines.iter().flatten().map(|line| line.text()).collect();
        Remark {
            source: Some(index),
            signature: Signature {
                author: authors.name(tree, node),
                created: tree
                    .attribute(node, "created")
                    .unwrap_or_default()
                    .into_owned(),
            },
            text: lines.join("\n").replace(LINE_BREAK, "\n"),
            ..Remark::default()
        }
    };
    let all = nodes(tree, false).into_iter().enumerate();
    all.map(|(index, node)| {
        let status = tree.attribute(node, "status");
        let answers = replies(tree, node).into_iter().enumerate();
        let pos = tree.child(node, THREAD, "pos");
        Comment {
            thread: Thread {
                remark: remark(node, index),
                is_resolved: status.is_some_and(|status| status != "active"),
                replies: answers.map(|(at, node)| remark(node, at)).collect(),
            },
            shape: anchor(tree, node).filter(|shape| shapes.iter().any(|known| known.id == *shape)),
            at: pos.and_then(|pos| Some((number(tree, pos, "x")?, number(tree, pos, "y")?))),
        }
    })
    .collect()
}

/// Фигура, на которую указывает привязка к объекту или к тексту в нём.
fn anchor(tree: &XmlTree, comment: NodeId) -> Option<ShapeId> {
    const MARKS: [&str; 5] = ["spMk", "grpSpMk", "picMk", "cxnSpMk", "graphicFrameMk"];
    let mut lists = tree.elements(comment);
    let list = lists.find(|node| matches!(tree.local_name(*node), "deMkLst" | "txMkLst"))?;
    let mut marks = tree.elements(list);
    // Первой стоит внешняя фигура, за ней — вложенные.
    let mark = marks.find(|node| MARKS.contains(&tree.local_name(*node)))?;
    number(tree, mark, "id").map(ShapeId)
}

/// Прежние ответы лежат рядом с примечаниями и называют автора и номер того,
/// на что отвечают.
fn old(tree: &XmlTree, authors: &Authors) -> Vec<Comment> {
    let nodes = nodes(tree, true);
    let key = |node: NodeId| -> Option<(u32, u32)> {
        Some((number(tree, node, "authorId")?, number(tree, node, "idx")?))
    };
    let mut known = HashMap::new();
    for (index, node) in nodes.iter().enumerate() {
        if let Some(key) = key(*node) {
            known.entry(key).or_insert(index);
        }
    }
    let threading = |node: NodeId| tree.descendants_named(node, LATER, "threadingInfo").next();
    let parents: Vec<Option<usize>> = nodes
        .iter()
        .map(|node| {
            let parent = tree.child(threading(*node)?, LATER, "parentCm")?;
            known.get(&key(parent)?).copied()
        })
        .collect();
    let root = |index: usize| {
        let mut at = index;
        // Ответ на ответ попадает в то же обсуждение. Круг в чужом файле
        // обрывается по числу шагов.
        for _ in 0..nodes.len() {
            match parents[at] {
                Some(parent) => at = parent,
                None => return at,
            }
        }
        index
    };
    let mut output: Vec<(usize, Comment)> = Vec::new();
    let mut answers = Vec::new();
    for (index, node) in nodes.iter().enumerate() {
        let created = tree.attribute(*node, "dt").unwrap_or_default();
        let bias = threading(*node).and_then(|info| number::<i32>(tree, info, "timeZoneBias"));
        // Местное время с известным сдвигом приводится к UTC.
        let created = bias
            .and_then(|bias| Some(Moment::parse(&created)?.shift(bias.into()).to_iso()))
            .unwrap_or_else(|| created.into_owned());
        let text = tree.child(*node, ns::SLIDE, "text");
        let remark = Remark {
            source: Some(index),
            signature: Signature {
                author: authors.name(tree, *node),
                created,
            },
            text: text.map(|text| tree.text(text)).unwrap_or_default(),
            ..Remark::default()
        };
        let root = root(index);
        if root != index {
            answers.push((root, remark));
            continue;
        }
        let pos = tree.child(*node, ns::SLIDE, "pos");
        let place = |name| {
            let value = number::<i64>(tree, pos?, name)?;
            Some(value.saturating_mul(UNIT.0) / UNIT.1)
        };
        output.push((
            index,
            Comment {
                thread: Thread::new(remark),
                at: place("x").zip(place("y")),
                ..Comment::default()
            },
        ));
    }
    for (root, remark) in answers {
        if let Some((_, comment)) = output.iter_mut().find(|(index, _)| *index == root) {
            comment.thread.replies.push(remark);
        }
    }
    output.into_iter().map(|(_, comment)| comment).collect()
}
