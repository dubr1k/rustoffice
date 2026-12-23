//! Примечания DOCX для CLI и MCP. Адрес — `c1`, у ответов тот же счёт.

use std::collections::BTreeMap;
use std::ops::Range;

use ro_documents::zoned_stamp;
use ro_i18n::{Language, Phrase};
use ro_writer::{
    CommentEdit, CommentId, CommentRange, Document, Paragraph, Position, Selection, Thread,
};

use super::writer::{part, span};
use super::{comments as shared, message};
use crate::scratch::Scratch;
use crate::{Change, CommandError, Edit, Item};

/// Номер существующего примечания. `None` — адрес чего-то другого.
pub(super) fn find(document: &Document, at: &str) -> Option<CommentId> {
    let id = CommentId::parse(at.trim())?;
    document.comment(id).map(|_| id)
}

/// Номера обсуждений, к которым относится текст абзаца.
pub(super) fn addresses(paragraph: &Paragraph) -> Option<Vec<String>> {
    let runs = paragraph.content.runs().iter();
    let ids: std::collections::BTreeSet<CommentId> = runs
        .flat_map(|run| run.format.comments.iter().copied())
        .collect();
    (!ids.is_empty()).then(|| ids.iter().map(ToString::to_string).collect())
}

pub(super) fn describe(
    document: &Document,
    id: CommentId,
    ranges: &BTreeMap<CommentId, CommentRange>,
) -> Option<Item> {
    let comment = document.comment(id)?;
    let thread = &comment.thread;
    let item = shared::describe("", thread, thread.find(id)?);
    let place = document.comment_place(comment, ranges);
    let range = ranges.get(&thread.id());
    let text = range.map(|(from, to)| {
        let selection = Selection {
            anchor: *from,
            head: *to,
        };
        document.selected_text(&selection)
    });
    let replies = (thread.id() == id && !thread.replies.is_empty())
        .then(|| shared::value("", thread).remove("replies"));
    Some(
        item.maybe("paragraph", place.map(|id| id.to_string()))
            .maybe("about", text)
            .maybe("answers", replies.flatten()),
    )
}

/// Обсуждение начинается и кончается внутри разрешённой области.
pub(super) fn covers(document: &Document, scope: &str, id: CommentId) -> bool {
    let Ok(scope) = span(document, scope) else {
        return false;
    };
    let ranges = document.comment_ranges();
    let comment = document.comment(id);
    let ends = comment.and_then(|comment| {
        let last = ranges
            .get(&comment.thread.id())
            .map(|(_, end)| end.paragraph);
        let first = document.comment_place(comment, &ranges)?;
        Some([first, last.unwrap_or(first)])
    });
    let inside = |id| {
        document
            .index_of(id)
            .is_ok_and(|index| scope.contains(&index))
    };
    ends.is_some_and(|ends| ends.into_iter().all(inside))
}

pub(super) fn add(
    scratch: &mut Scratch<Document>,
    at: &str,
    find: Option<&str>,
    text: &str,
    author: Option<&String>,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let range = span(document, at)?;
    let paragraphs = &document.paragraphs()[range];
    let place = |paragraph: &Paragraph, range: Range<usize>| Selection {
        anchor: Position::new(paragraph.id, range.start),
        head: Position::new(paragraph.id, range.end),
    };
    let selection = match (find, paragraphs) {
        (Some(_), [paragraph]) => place(paragraph, part(document, paragraph.id, find)?),
        (Some(_), _) => {
            return Err(CommandError::invalid(&Phrase::new(
                "find ищет текст внутри одного абзаца",
                "find looks for text inside one paragraph",
            )));
        }
        (None, [first, .., last]) => Selection {
            anchor: Position::new(first.id, 0),
            head: Position::new(last.id, last.len()),
        },
        (None, [paragraph]) => place(paragraph, 0..paragraph.len()),
        (None, []) => return Err(CommandError::unknown_address(at)),
    };
    let mut signature = shared::sign(author);
    signature.created = zoned_stamp(0);
    let edit = CommentEdit::Add {
        signature,
        text: text.to_owned(),
    };
    let edit = scratch.model().edit_comments(&selection, &edit);
    scratch.commit(edit.map_err(|error| message(&error))?)?;
    Ok(newest(scratch.model()))
}

/// Правит начатое обсуждение: отвечает, отмечает решённым, меняет текст или
/// удаляет.
pub(super) fn change(
    scratch: &mut Scratch<Document>,
    at: &str,
    id: CommentId,
    edit: &Edit,
    language: Language,
) -> Result<Vec<Change>, CommandError> {
    let document = scratch.model();
    let Some(mut change) = shared::thread_edit(edit, id) else {
        return Err(CommandError::unknown_address(at));
    };
    if let ro_writer::ThreadEdit::Reply { signature, .. } = &mut change {
        signature.created = zoned_stamp(0);
    }
    let show = |document: &Document| {
        let comment = document.comment(id).map(|comment| &comment.thread);
        let text = |thread: &Thread| thread.find(id).map(|remark| remark.text.clone());
        match edit {
            Edit::ResolveComment { .. } => {
                super::on_off(comment.is_some_and(|thread| thread.is_resolved), language)
            }
            _ => comment.and_then(text).unwrap_or_default(),
        }
    };
    let before = show(document);
    let done = document.edit_comments(&Selection::default(), &CommentEdit::Thread(change));
    scratch.commit(done.map_err(|error| message(&error))?)?;
    Ok(match edit {
        Edit::ReplyComment { .. } => newest(scratch.model()),
        _ => {
            let after = match edit {
                Edit::Delete { .. } => language.pick("удалено", "deleted").to_owned(),
                _ => show(scratch.model()),
            };
            vec![Change {
                at: at.to_owned(),
                before,
                after,
                ..Change::default()
            }]
        }
    })
}

/// Новое высказывание с его адресом.
fn newest(document: &Document) -> Vec<Change> {
    let threads = document.comments.iter().map(|comment| &comment.thread);
    let remark = shared::newest(threads);
    let change = remark.map(|remark| Change {
        at: remark.id.to_string(),
        after: remark.text.clone(),
        ..Change::default()
    });
    change.into_iter().collect()
}
