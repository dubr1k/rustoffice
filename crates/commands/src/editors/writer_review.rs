//! Исправления DOCX: запись, перечень и решение.

use ro_documents::zoned_stamp;
use ro_i18n::{Language, Phrase};
use ro_writer::{Document, Paragraph, Position, ReviewScope, RevisionKind, Signature};
use serde_json::{Value, json};

use super::message;
use crate::scratch::Scratch;
use crate::{Change, CommandError};

fn sign(scratch: &mut Scratch<Document>, author: &str) {
    let signature = Signature::new(author, zoned_stamp(0));
    scratch.brief(|document| document.reviewer = signature);
}

/// Подписывает исправления, если документ открыт с включённой записью и
/// автора никто не назвал.
pub(super) fn prepare(scratch: &mut Scratch<Document>) {
    let document = scratch.model();
    if document.tracks_changes && document.reviewer.created.is_empty() {
        sign(scratch, "");
    }
}

pub(super) fn track(
    scratch: &mut Scratch<Document>,
    enabled: bool,
    author: Option<&str>,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let show = |document: &Document| super::on_off(document.tracks_changes, language);
    let before = show(scratch.model());
    scratch.commit(scratch.model().track_changes(enabled))?;
    if let Some(author) = author {
        sign(scratch, author);
    }
    prepare(scratch);
    Ok(vec![Change {
        at: "document".into(),
        before,
        after: show(scratch.model()),
        ..Change::default()
    }])
}

/// Исправления абзаца. У исправления конца абзаца текста нет.
pub(super) fn describe(paragraph: &Paragraph) -> Option<Vec<Value>> {
    let mut output = Vec::new();
    let mut at = 0;
    for run in paragraph.content.runs() {
        let text = &paragraph.text()[at..at + run.len];
        at += run.len;
        for mark in run.format.revision.iter().flat_map(|mark| mark.chain()) {
            let mut item = json!({
                "id": mark.id, "kind": kind(mark.kind), "author": mark.author, "text": text,
            });
            if !mark.created.is_empty() {
                item["created"] = json!(mark.created);
            }
            output.push(item);
        }
    }
    for mark in paragraph.mark.iter().flat_map(|mark| mark.chain()) {
        output.push(json!({
            "id": mark.id, "kind": kind(mark.kind), "author": mark.author, "paragraph_end": true,
        }));
    }
    (!output.is_empty()).then_some(output)
}

fn kind(kind: RevisionKind) -> &'static str {
    match kind {
        RevisionKind::Inserted => "inserted",
        RevisionKind::Deleted => "deleted",
    }
}

/// Все исправления документа вместе с колонтитулами.
fn count(document: &Document) -> usize {
    let all = document
        .paragraphs()
        .iter()
        .chain(document.hidden_paragraphs());
    all.map(|paragraph| paragraph.revisions().count()).sum()
}

pub(super) fn resolve(
    scratch: &mut Scratch<Document>,
    (id, at, author): (Option<&str>, Option<&str>, Option<&str>),
    accept: bool,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let range = match at {
        Some(at) => {
            let range = super::writer::span(document, at)?;
            let paragraphs = &document.paragraphs()[range];
            let ends = paragraphs.first().zip(paragraphs.last());
            ends.map(|(first, last)| {
                let start = Position::new(first.id, 0);
                (start, Position::new(last.id, last.len()), true)
            })
        }
        None => None,
    };
    let scope = ReviewScope {
        range,
        author: author.map(str::to_owned),
        id: id.map(str::to_owned),
    };
    let edit = document.resolve_revisions(&scope, accept, None);
    let edit = edit.map_err(|error| message(&error))?;
    if edit.operations.is_empty() {
        return Err(match id.or(at) {
            Some(address) => CommandError::unknown_address(address),
            None => CommandError::invalid(&Phrase::new(
                "подходящих исправлений нет",
                "there are no matching tracked changes",
            )),
        });
    }
    let known = count(document);
    let mut changes = super::writer::whole(scratch, edit)?;
    if id.is_none() {
        changes.insert(
            0,
            Change {
                at: "revisions".into(),
                before: known.to_string(),
                after: count(scratch.model()).to_string(),
                ..Change::default()
            },
        );
    }
    Ok(changes)
}
