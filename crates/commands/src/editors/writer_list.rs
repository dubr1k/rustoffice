//! Списки документа для CLI и MCP.

use ro_i18n::Phrase;
use ro_writer::{Document, ListEdit, ListPreset, ParagraphId, Position, Selection};

use super::message;
use super::writer::span;
use crate::edit::ListKind;
use crate::scratch::Scratch;
use crate::{Change, CommandError};

pub(super) struct ListChange {
    pub kind: Option<ListKind>,
    /// Уровень с единицы.
    pub level: Option<u8>,
    pub start: Option<u32>,
    pub continues: bool,
}

fn preset(kind: ListKind) -> Option<ListPreset> {
    Some(match kind {
        ListKind::None => return None,
        ListKind::Bullets => ListPreset::Bullets,
        ListKind::Dashes => ListPreset::Dashes,
        ListKind::Checks => ListPreset::Checks,
        ListKind::Numbers => ListPreset::Numbers,
        ListKind::Parentheses => ListPreset::Parentheses,
        ListKind::Russian => ListPreset::Russian,
        ListKind::Latin => ListPreset::Latin,
        ListKind::Roman => ListPreset::Roman,
        ListKind::Outline => ListPreset::Outline,
    })
}

pub(super) fn set(
    scratch: &mut Scratch<Document>,
    at: &str,
    change: ListChange,
) -> Result<Vec<Change>, CommandError> {
    let range = span(scratch.model(), at)?;
    let ids: Vec<ParagraphId> = scratch.model().paragraphs()[range]
        .iter()
        .map(|paragraph| paragraph.id)
        .collect();
    let (Some(first), Some(last)) = (ids.first(), ids.last()) else {
        return Err(CommandError::unknown_address(at));
    };
    let numbering = change.start.is_some() || change.continues;
    let is_empty = change.kind.is_none() && change.level.is_none() && !numbering;
    let is_removed = change.kind == Some(ListKind::None);
    if is_empty
        || (change.start.is_some() && change.continues)
        || (is_removed && (change.level.is_some() || numbering))
    {
        return Err(CommandError::invalid(&Phrase::new(
            "укажите kind, level, start или continue. start не сочетается с continue, а none — с остальными полями",
            "give kind, level, start or continue. start cannot be used with continue, and none with other fields",
        )));
    }
    let before = labels(scratch.model(), &ids);
    let selection = Selection {
        anchor: Position::new(*first, 0),
        head: Position::new(*last, 0),
    };
    match change.kind {
        Some(kind) => {
            let document = scratch.model();
            let edit = match preset(kind) {
                Some(preset) => document.make_list(&selection, preset),
                None => document.set_list(&selection, None),
            };
            scratch.commit(edit.map_err(|error| message(&error))?)?;
        }
        None if before.iter().any(Option::is_none) => {
            return Err(CommandError::invalid(&Phrase::new(
                "абзац не входит в список, укажите kind",
                "the paragraph is not in a list, give kind",
            )));
        }
        None => {}
    }
    if let Some(level) = change.level {
        for id in &ids {
            let known = scratch.model().paragraph(*id);
            let known = known.map_err(|error| message(&error))?;
            let current = known.list.as_ref().map_or(0, |mark| mark.level);
            let wanted = level.checked_sub(1).filter(|level| *level < 9);
            let wanted = wanted.ok_or_else(|| {
                CommandError::invalid(&Phrase::new(
                    "уровень списка — от 1 до 9",
                    "a list level is from 1 to 9",
                ))
            })?;
            let step = wanted as i8 - current as i8;
            let caret = Selection::caret(Position::new(*id, 0));
            let edit = scratch.model().edit_list(&caret, &ListEdit::Shift(step));
            scratch.commit(edit.map_err(|error| message(&error))?)?;
            let paragraph = scratch.model().paragraph(*id).ok();
            let mark = paragraph.and_then(|paragraph| paragraph.list.as_ref());
            if mark.is_none_or(|mark| mark.level != wanted) {
                return Err(CommandError::invalid(&Phrase::new(
                    "в этом списке нет такого уровня",
                    "the list has no such level",
                )));
            }
        }
    }
    let numbering = match change.start {
        Some(start) => Some(ListEdit::Restart(start)),
        None => change.continues.then_some(ListEdit::Continue),
    };
    if let Some(numbering) = numbering {
        let edit = scratch.model().edit_list(&selection, &numbering);
        scratch.commit(edit.map_err(|error| message(&error))?)?;
    }
    let after = labels(scratch.model(), &ids);
    let pairs = before.into_iter().zip(after);
    Ok(ids
        .iter()
        .zip(pairs)
        .map(|(id, (before, after))| Change {
            at: id.to_string(),
            before: before.unwrap_or_default(),
            after: after.unwrap_or_default(),
            ..Change::default()
        })
        .collect())
}

fn labels(document: &Document, ids: &[ParagraphId]) -> Vec<Option<String>> {
    let label = |id: &ParagraphId| {
        let paragraph = document.paragraph(*id).ok()?;
        paragraph.list.as_ref().map(|mark| mark.label.clone())
    };
    ids.iter().map(label).collect()
}
