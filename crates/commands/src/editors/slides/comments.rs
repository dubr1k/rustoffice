//! Примечания слайдов. Адрес — `s256/c1`, у ответов тот же счёт.

use ro_i18n::{Language, Phrase};
use ro_slides::{CommentEdit, CommentId, Presentation, Slide, SlideId};
use serde_json::Value;

use super::address::{Spot, spot};
use super::objects::{Deck, step};
use super::on_off;
use crate::editors::comments as shared;
use crate::{Change, CommandError, Edit, Item};

fn prefix(slide: &Slide) -> String {
    format!("{}/", slide.id)
}

/// Обсуждения слайда для ответа о нём.
pub(super) fn value(slide: &Slide) -> Option<Value> {
    let all = slide.comments.iter().map(|comment| {
        let mut output = shared::value(&prefix(slide), &comment.thread);
        if let Some(shape) = comment.anchor(slide) {
            output.insert("shape".into(), format!("{}/{}", slide.id, shape.id).into());
        }
        Value::Object(output)
    });
    let all: Vec<Value> = all.collect();
    (!all.is_empty()).then(|| all.into())
}

pub(super) fn describe(slide: &Slide, id: CommentId) -> Option<Item> {
    let comment = slide.comment(id)?;
    let shape = comment.anchor(slide);
    Some(
        shared::describe(&prefix(slide), &comment.thread, comment.thread.find(id)?).maybe(
            "shape",
            shape.map(|shape| format!("{}/{}", slide.id, shape.id)),
        ),
    )
}

/// `None` — операция не о примечаниях.
pub(super) fn edit(
    scratch: &mut Deck,
    edit: &Edit,
    language: Language,
) -> Result<Option<Vec<Change>>, CommandError> {
    let deck = scratch.model();
    let at = match edit {
        Edit::AddComment { find: Some(_), .. } => {
            return Err(CommandError::invalid(&Phrase::new(
                "find есть только у примечаний DOCX",
                "find works for DOCX comments only",
            )));
        }
        Edit::AddComment {
            at, text, author, ..
        } => {
            let (slide, shape) = match spot(deck, at)? {
                Spot::Slide(slide) => (slide, None),
                Spot::Shape(slide, shape) => (slide, Some(shape)),
                _ => return Err(CommandError::unknown_address(at)),
            };
            let edit = CommentEdit::Add {
                shape,
                signature: shared::sign(author.as_ref()),
                text: text.clone(),
            };
            return added(scratch, at, slide, &edit).map(Some);
        }
        Edit::ReplyComment { at, .. }
        | Edit::ResolveComment { at, .. }
        | Edit::SetText { at, .. }
        | Edit::Delete { at } => at,
        _ => return Ok(None),
    };
    let Spot::Comment(slide, id) = spot(deck, at)? else {
        return match edit {
            Edit::Delete { .. } => Ok(None),
            _ => Err(CommandError::unknown_address(at)),
        };
    };
    let Some(change) = shared::thread_edit(edit, id).map(CommentEdit::Thread) else {
        return Ok(None);
    };
    let run = |deck: &Presentation| deck.edit_comments(slide, &change);
    let text = |deck: &Presentation| {
        let remark = deck.slide(slide).ok().and_then(|slide| slide.remark(id));
        remark.map(|remark| remark.text.clone()).unwrap_or_default()
    };
    Ok(Some(match edit {
        Edit::ReplyComment { .. } => added(scratch, at, slide, &change)?,
        Edit::ResolveComment { .. } => {
            let show = |deck: &Presentation| {
                let known = deck.slide(slide).ok().and_then(|slide| slide.comment(id));
                let is_resolved = known.is_some_and(|known| known.thread.is_resolved);
                on_off(is_resolved, language)
            };
            step(scratch, at, show, run)?
        }
        Edit::Delete { .. } => {
            let mut changes = step(scratch, at, text, run)?;
            language
                .pick("удалено", "deleted")
                .clone_into(&mut changes[0].after);
            changes
        }
        _ => step(scratch, at, text, run)?,
    }))
}

/// Записывает новое высказывание и сообщает его адрес.
fn added(
    scratch: &mut Deck,
    at: &str,
    slide: SlideId,
    edit: &CommentEdit,
) -> Result<Vec<Change>, CommandError> {
    let show = |_: &Presentation| String::new();
    let mut changes = step(scratch, at, show, |deck| deck.edit_comments(slide, edit))?;
    let known = scratch.model().slide(slide).ok();
    let known = known
        .and_then(|slide| shared::newest(slide.comments.iter().map(|comment| &comment.thread)));
    if let Some(remark) = known {
        changes[0].at = format!("{slide}/{}", remark.id);
        changes[0].after.clone_from(&remark.text);
    }
    Ok(changes)
}
