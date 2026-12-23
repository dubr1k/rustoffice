//! Сноски документа для CLI и MCP. Адрес `f2` — сноска, `e1` — концевая.

use ro_writer::{Document, NoteKind, ObjectKind, Paragraph, Position};
use serde_json::{Value, json};

use super::message;
use super::writer::span;
use crate::scratch::Scratch;
use crate::{Change, CommandError};

fn address(kind: NoteKind, id: &str) -> String {
    let letter = match kind {
        NoteKind::Footnote => 'f',
        NoteKind::Endnote => 'e',
    };
    format!("{letter}{id}")
}

fn find<'a>(document: &'a Document, address: &str) -> Result<&'a ro_writer::Note, CommandError> {
    let found = if let Some(id) = address.strip_prefix('f') {
        document.note(NoteKind::Footnote, id)
    } else if let Some(id) = address.strip_prefix('e') {
        document.note(NoteKind::Endnote, id)
    } else {
        None
    };
    found.ok_or_else(|| CommandError::unknown_address(address))
}

/// Сноски абзаца. `None`, если их нет.
pub(super) fn describe(document: &Document, paragraph: &Paragraph) -> Option<Vec<Value>> {
    let objects = paragraph.content.objects().iter();
    let notes: Vec<Value> = objects
        .filter_map(|object| {
            let kind = match object.kind {
                ObjectKind::Footnote => NoteKind::Footnote,
                ObjectKind::Endnote => NoteKind::Endnote,
                _ => return None,
            };
            let note = document.note(kind, &object.label)?;
            let mut value = json!({
                "id": address(kind, &note.id),
                "number": document.mark_label(object),
                "text": note.text,
            });
            if note.is_protected {
                value["read_only"] = json!(true);
            }
            Some(value)
        })
        .collect();
    (!notes.is_empty()).then_some(notes)
}

/// Все знаки сноски стоят внутри разрешённой области.
pub(super) fn covers(document: &Document, scope: &str, note: &str) -> bool {
    let (Ok(scope), Ok(note)) = (span(document, scope), find(document, note)) else {
        return false;
    };
    let marks = document.note_marks(note.kind, &note.id);
    !marks.is_empty()
        && marks.iter().all(|mark| {
            document
                .index_of(mark.paragraph)
                .is_ok_and(|index| scope.contains(&index))
        })
}

pub(super) fn add(
    scratch: &mut Scratch<Document>,
    at: Position,
    text: &str,
    endnote: bool,
) -> Result<Vec<Change>, CommandError> {
    let kind = match endnote {
        true => NoteKind::Endnote,
        false => NoteKind::Footnote,
    };
    let edit = scratch.model().insert_note(at, kind, text);
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    // Новая запись добавлена последней.
    let after = scratch.model().notes.last();
    Ok(vec![Change {
        at: at.paragraph.to_string(),
        after: after
            .map(|note| format!("{}: {}", address(note.kind, &note.id), note.text))
            .unwrap_or_default(),
        ..Change::default()
    }])
}

pub(super) fn set(
    scratch: &mut Scratch<Document>,
    note: &str,
    text: Option<&str>,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let known = find(document, note)?;
    let before = known.text.clone();
    let marks = document.note_marks(known.kind, &known.id);
    let at = marks
        .first()
        .map(|mark| mark.paragraph.to_string())
        .unwrap_or_default();
    let edit = match text {
        Some(text) => document.set_note(known.kind, &known.id, text),
        None => document.remove_note(known.kind, &known.id),
    };
    scratch.commit(edit.map_err(|e| message(&e))?)?;
    Ok(vec![Change {
        at,
        before,
        after: find(scratch.model(), note)
            .map(|note| note.text.clone())
            .unwrap_or_default(),
        ..Change::default()
    }])
}
