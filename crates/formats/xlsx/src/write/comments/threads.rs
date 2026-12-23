//! Обсуждения с ответами.

use std::collections::HashMap;

use ro_calc::Cell;
use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree, escape_attribute};
use ro_comments::Remark;
use ro_opc::Package;
use ro_sheets::SheetComment;

use super::people::{NAMESPACE, People};
use super::{Change, HEAD, append, free_part, is_at, text_of};
use crate::read::comments::{parts, people, thread_nodes, threads};
use crate::{XlsxError, guid};

const RELATION: &str = "http://schemas.microsoft.com/office/2017/10/relationships/threadedComment";
const TYPE: &str = "application/vnd.ms-excel.threadedcomments+xml";

/// Номера новых обсуждений. Их повторяет заглушка в прежней части.
pub(super) type Marks = HashMap<Cell, String>;

pub(super) fn write(
    package: &mut Package,
    main: &str,
    sheet: &str,
    changes: &[Change<'_>],
    has_threads: bool,
) -> Result<Marks, XlsxError> {
    let mut marks = Marks::new();
    let known = parts(package, sheet, "threadedComment")?.into_iter().next();
    if known.is_none() && !has_threads {
        return Ok(marks);
    }
    let part = match known {
        Some(part) => part,
        None => {
            let part = free_part(package, "xl/threadedComments/threadedComment", "xml");
            let body = format!("{HEAD}<ThreadedComments xmlns=\"{NAMESPACE}\"/>");
            package.add_part(&part, TYPE, body.into_bytes())?;
            package.add_relationship(sheet, RELATION, &part)?;
            part
        }
    };
    let tree = package.xml(&part)?;
    let known = threads(&tree, &people(package, main)?);
    let ids = thread_nodes(&tree).into_iter();
    let ids = ids.filter_map(|node| Some(tree.attribute(node, "id")?.into_owned()));
    let mut writer = Writer {
        tree: &tree,
        part: &part,
        taken: ids.collect(),
        people: People::open(package, main)?,
        added: String::new(),
        patch: Patch::new(),
    };
    for change in changes {
        match change {
            Change::Remove(old) if !old.is_note => {
                let nodes = thread_nodes(&tree).into_iter();
                for node in nodes.filter(|node| is_at(&tree, *node, old.cell)) {
                    writer.patch.delete(tree.span(node));
                }
            }
            Change::Rewrite(new) if !new.is_note => {
                let found = known.iter().find(|(old, _)| old.cell == new.cell);
                if let Some((old, nodes)) = found {
                    writer.rewrite(old, nodes, new);
                }
            }
            Change::Add(new) if !new.is_note => {
                let done = new.thread.is_resolved;
                let id = writer.remark(new.cell, &new.thread.remark, None, done);
                for reply in &new.thread.replies {
                    writer.remark(new.cell, reply, Some(&id), false);
                }
                marks.insert(new.cell, id);
            }
            _ => {}
        }
    }
    let Writer {
        added,
        mut patch,
        people,
        ..
    } = writer;
    append(&tree, tree.root(), &added, &mut patch);
    package.patch(&part, patch)?;
    people.finish(package)?;
    Ok(marks)
}

struct Writer<'a> {
    tree: &'a XmlTree,
    part: &'a str,
    taken: Vec<String>,
    people: People<'a>,
    added: String,
    patch: Patch,
}

impl Writer<'_> {
    fn remark(
        &mut self,
        cell: Cell,
        remark: &Remark,
        parent: Option<&str>,
        is_resolved: bool,
    ) -> String {
        let (author, created) = (&remark.signature.author, &remark.signature.created);
        let seed = format!("{}/{cell}/{created}/{author}/{}", self.part, remark.text);
        let id = guid::free(&seed, &self.taken);
        self.taken.push(id.clone());
        let person = self.people.id(author);
        let p = self.tree.prefix(self.tree.root());
        // Excel ждёт время по UTC без пояса.
        let time = match created.trim_end_matches('Z') {
            "" => String::new(),
            time => format!(" dT=\"{}\"", escape_attribute(time)),
        };
        let parent = parent.map(|id| format!(" parentId=\"{}\"", escape_attribute(id)));
        let done = if is_resolved { " done=\"1\"" } else { "" };
        self.added.push_str(&format!(
            "<{p}threadedComment ref=\"{cell}\"{time} personId=\"{person}\" id=\"{id}\"{}{done}><{p}text>{}</{p}text></{p}threadedComment>",
            parent.unwrap_or_default(),
            text_of(&remark.text),
        ));
        id
    }

    fn rewrite(&mut self, old: &SheetComment, nodes: &[NodeId], new: &SheetComment) {
        let tree = self.tree;
        let wanted: Vec<&Remark> = new.thread.remarks().collect();
        let mut free = vec![true; wanted.len()];
        // Сначала находятся неизменившиеся высказывания, затем исправленные.
        let mut take = |matches: &dyn Fn(&Remark) -> bool| {
            let mut all = wanted.iter().zip(&free);
            let at = all.position(|(remark, free)| *free && matches(remark))?;
            free[at] = false;
            Some(wanted[at])
        };
        let remarks = || old.thread.remarks();
        let exact: Vec<bool> = remarks()
            .map(|old| {
                take(&|new| new.signature == old.signature && new.text == old.text).is_some()
            })
            .collect();
        for ((old, node), is_exact) in remarks().zip(nodes).zip(exact) {
            if is_exact {
                continue;
            }
            match take(&|new| new.signature == old.signature) {
                Some(new) => self.text(*node, &new.text),
                None => self.patch.delete(tree.span(*node)),
            }
        }
        let Some(root) = nodes.first() else { return };
        if old.thread.is_resolved != new.thread.is_resolved {
            let done = if new.thread.is_resolved { "1" } else { "0" };
            self.patch.set_attribute(tree, *root, "done", Some(done));
        }
        let parent = tree.attribute(*root, "id").unwrap_or_default().into_owned();
        for (remark, is_new) in wanted.iter().zip(free) {
            if is_new {
                self.remark(new.cell, remark, Some(&parent), false);
            }
        }
    }

    /// Новый текст. Упоминания указывают на места прежнего и пропадают.
    fn text(&mut self, node: NodeId, text: &str) {
        let tree = self.tree;
        let p = tree.prefix(node);
        let body = format!("<{p}text>{}</{p}text>", text_of(text));
        let mut known = false;
        for part in tree.elements(node) {
            match tree.local_name(part) {
                "text" => {
                    self.patch.replace(tree.span(part), body.clone());
                    known = true;
                }
                "mentions" => self.patch.delete(tree.span(part)),
                _ => {}
            }
        }
        if !known {
            append(tree, node, &body, &mut self.patch);
        }
    }
}
