//! Прежняя часть примечаний: заметки и заглушки обсуждений.

use ro_codecs::Patch;
use ro_codecs::xml::{NodeId, XmlTree};
use ro_i18n::Language;
use ro_opc::{Package, ns};
use ro_sheets::SheetComment;

use super::threads::Marks;
use super::{Change, HEAD, append, free_part, is_at, placeholder, text_of};
use crate::XlsxError;
use crate::read::comments::{PLACEHOLDER, note_nodes, parts};

const RELATION: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";
const TYPE: &str = "application/vnd.openxmlformats-officedocument.spreadsheetml.comments+xml";
const REVISION: &str = "http://schemas.microsoft.com/office/spreadsheetml/2014/revision";

pub(super) fn write(
    package: &mut Package,
    sheet: &str,
    changes: &[Change<'_>],
    marks: &Marks,
    language: Language,
) -> Result<(), XlsxError> {
    let known = parts(package, sheet, "comments")?.into_iter().next();
    let part = match known {
        Some(part) => part,
        None if !changes.iter().any(|c| matches!(c, Change::Add(_))) => return Ok(()),
        None => {
            let part = free_part(package, "xl/comments", "xml");
            let body = format!(
                "{HEAD}<comments xmlns=\"{}\" xmlns:mc=\"http://schemas.openxmlformats.org/markup-compatibility/2006\" xmlns:xr=\"{REVISION}\" mc:Ignorable=\"xr\"><authors></authors><commentList></commentList></comments>",
                ns::SHEET
            );
            package.add_part(&part, TYPE, body.into_bytes())?;
            package.add_relationship(sheet, RELATION, &part)?;
            part
        }
    };
    let tree = package.xml(&part)?;
    let mut patch = Patch::new();
    let p = tree.prefix(tree.root());
    let names = tree.child(tree.root(), ns::SHEET, "authors");
    let mut count = names.map_or(0, |list| tree.elements(list).count());
    let (mut authors, mut added) = (String::new(), String::new());
    let nodes = note_nodes(&tree);
    let body = |comment: &SheetComment| {
        let text = match comment.is_note {
            true => comment.thread.remark.text.clone(),
            false => placeholder(comment, language),
        };
        format!(
            "<{p}text><{p}t xml:space=\"preserve\">{}</{p}t></{p}text>",
            text_of(&text)
        )
    };
    for change in changes {
        match change {
            Change::Remove(old) => {
                for node in nodes.iter().filter(|node| is_at(&tree, **node, old.cell)) {
                    patch.delete(tree.span(*node));
                }
            }
            Change::Rewrite(new) => {
                for node in nodes.iter().filter(|node| is_at(&tree, **node, new.cell)) {
                    if let Some(text) = tree.child(*node, ns::SHEET, "text") {
                        patch.replace(tree.span(text), body(new));
                    }
                }
            }
            Change::Add(new) => {
                let mark = marks.get(&new.cell);
                let author = match mark {
                    Some(id) => format!("{PLACEHOLDER}{id}"),
                    None => new.thread.remark.signature.author.clone(),
                };
                authors.push_str(&format!("<{p}author>{}</{p}author>", text_of(&author)));
                // Незнакомое пространство имён старый Excel счёл бы ошибкой.
                let own = mark.filter(|_| knows_revisions(&tree, tree.root()));
                let own = own
                    .map(|id| format!(" xr:uid=\"{id}\""))
                    .unwrap_or_default();
                added.push_str(&format!(
                    "<{p}comment ref=\"{}\" authorId=\"{count}\" shapeId=\"0\"{own}>{}</{p}comment>",
                    new.cell,
                    body(new)
                ));
                count += 1;
            }
        }
    }
    match names {
        Some(list) => append(&tree, list, &authors, &mut patch),
        None if !authors.is_empty() => {
            let start = tree.open_tag(tree.root()).end;
            patch.insert(start, format!("<{p}authors>{authors}</{p}authors>"));
        }
        None => {}
    }
    match tree.child(tree.root(), ns::SHEET, "commentList") {
        Some(list) => append(&tree, list, &added, &mut patch),
        None if !added.is_empty() => {
            let list = format!("<{p}commentList>{added}</{p}commentList>");
            append(&tree, tree.root(), &list, &mut patch);
        }
        None => {}
    }
    package.patch(&part, patch)?;
    Ok(())
}

fn knows_revisions(tree: &XmlTree, root: NodeId) -> bool {
    let open = &tree.source()[tree.open_tag(root)];
    let is_declared = open.contains(&format!("xmlns:xr=\"{REVISION}\""));
    let mut attributes = tree.attributes(root).into_iter();
    is_declared
        && attributes.any(|known| {
            known.local == "Ignorable"
                && tree.source()[known.value_range]
                    .split_whitespace()
                    .any(|prefix| prefix == "xr")
        })
}
