//! Прежний вид примечаний: ответы лежат рядом и называют автора и номер.

use std::collections::HashMap;

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute, escape_text};
use ro_slides::{Comment, Remark, Slide};

use super::authors::Authors;
use super::{append, by_source};
use crate::read::comments::{LATER, UNIT, nodes};
use crate::read::number;
use ro_drawing::children::Children;

const ORDER: &[&str] = &["pos", "text", "extLst"];
const THREADING: &str = "{C676402C-5697-4E1C-873F-D02D1690AC5C}";

type Key = (String, u32);

struct Writer<'a> {
    p: String,
    authors: &'a mut Authors,
    /// Наибольший номер каждого автора в части.
    used: HashMap<String, u32>,
}

pub(super) fn update(
    tree: &XmlTree,
    slide: &Slide,
    origin: &[Comment],
    authors: &mut Authors,
    patch: &mut Patch,
) {
    let nodes = nodes(tree, true);
    let keys: Vec<Key> = nodes
        .iter()
        .map(|node| {
            let author = tree.attribute(*node, "authorId").unwrap_or_default();
            (author.into_owned(), number(tree, *node, "idx").unwrap_or(0))
        })
        .collect();
    let mut used = HashMap::new();
    for (author, index) in &keys {
        let last = used.entry(author.clone()).or_insert(0);
        *last = (*index).max(*last);
    }
    let p = tree.prefix(tree.root()).to_owned();
    for old in origin.iter().flat_map(|old| old.thread.remarks()) {
        let Some(node) = old.source.and_then(|at| nodes.get(at)) else {
            continue;
        };
        let mut all = slide.comments.iter().flat_map(|new| new.thread.remarks());
        match all.find(|remark| remark.source == old.source) {
            Some(new) if new.text != old.text => {
                let mut children = Children::new(tree, *node, ORDER);
                children.set(&["text"], text(&p, &new.text));
                children.write(patch);
            }
            Some(_) => {}
            None => patch.delete(tree.span(*node)),
        }
    }
    repoint(tree, slide, origin, &nodes, &keys, patch);
    let mut writer = Writer { p, authors, used };
    let mut added = String::new();
    for comment in &slide.comments {
        let root = match comment.thread.remark.source.and_then(|at| keys.get(at)) {
            Some(key) => key.clone(),
            None => writer.add(&comment.thread.remark, comment.at, None, &mut added),
        };
        let new = comment
            .thread
            .replies
            .iter()
            .filter(|reply| reply.source.is_none());
        for reply in new {
            writer.add(reply, comment.at, Some(&root), &mut added);
        }
    }
    if !added.is_empty() {
        append(tree, tree.root(), &added, patch);
    }
}

/// Ответ на удалённый ответ теперь относится прямо к примечанию.
fn repoint(
    tree: &XmlTree,
    slide: &Slide,
    origin: &[Comment],
    nodes: &[NodeId],
    keys: &[Key],
    patch: &mut Patch,
) {
    for old in origin {
        let root = old.thread.remark.source.and_then(|at| keys.get(at));
        let new = by_source(&slide.comments, old.thread.remark.source);
        let (Some((author, index)), Some(new)) = (root, new) else {
            continue;
        };
        let is_kept = |source: Option<usize>| new.thread.remarks().any(|own| own.source == source);
        let gone = old
            .thread
            .replies
            .iter()
            .filter(|reply| !is_kept(reply.source));
        let gone: Vec<&Key> = gone.filter_map(|reply| keys.get(reply.source?)).collect();
        let kept = old
            .thread
            .replies
            .iter()
            .filter(|reply| is_kept(reply.source));
        for node in kept.filter_map(|reply| nodes.get(reply.source?)) {
            let Some(parent) = tree.descendants_named(*node, LATER, "parentCm").next() else {
                continue;
            };
            let known = tree.attribute(parent, "authorId").unwrap_or_default();
            let number = number(tree, parent, "idx").unwrap_or(0);
            if gone
                .iter()
                .any(|(author, index)| *author == known && *index == number)
            {
                patch.set_attribute(tree, parent, "authorId", Some(author));
                patch.set_attribute(tree, parent, "idx", Some(&index.to_string()));
            }
        }
    }
}

fn text(p: &str, text: &str) -> String {
    format!("<{p}text>{}</{p}text>", escape_text(text))
}

impl Writer<'_> {
    fn add(
        &mut self,
        remark: &Remark,
        at: Option<(i64, i64)>,
        parent: Option<&Key>,
        output: &mut String,
    ) -> Key {
        let used = &self.used;
        let last = |author: &str| used.get(author).copied().unwrap_or(0);
        let (author, index) = self.authors.next(&remark.signature.author, last);
        let p = &self.p;
        let (x, y) = at.unwrap_or_default();
        let unit = |value: i64| (value.saturating_mul(UNIT.1) + UNIT.0 / 2) / UNIT.0;
        let parent = parent.map(|(author, index)| {
            format!("<p15:parentCm authorId=\"{author}\" idx=\"{index}\"/>")
        });
        output.push_str(&format!(
            "<{p}cm authorId=\"{author}\" dt=\"{}\" idx=\"{index}\"><{p}pos x=\"{}\" y=\"{}\"/>{}\
             <{p}extLst><{p}ext uri=\"{THREADING}\"><p15:threadingInfo xmlns:p15=\"{LATER}\" timeZoneBias=\"0\">{}</p15:threadingInfo></{p}ext></{p}extLst></{p}cm>",
            escape_attribute(&remark.signature.created),
            unit(x),
            unit(y),
            text(p, &remark.text),
            parent.unwrap_or_default(),
        ));
        (author, index)
    }
}
