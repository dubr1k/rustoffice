//! Общая часть примечаний для CLI и MCP: описание обсуждений и подпись.

use ro_comments::{CommentId, Remark, Signature, Thread, ThreadEdit};
use ro_documents::utc_stamp;
use serde_json::{Map, Value, json};

use crate::{Edit, Item};

/// Кто и когда написал. Без имени примечание подписано программой.
pub(super) fn sign(author: Option<&String>) -> Signature {
    Signature {
        author: author.cloned().unwrap_or_default(),
        created: utc_stamp(),
    }
}

/// Правка начатого обсуждения. `None` — операция о другом.
pub(super) fn thread_edit(edit: &Edit, id: CommentId) -> Option<ThreadEdit> {
    Some(match edit {
        Edit::ReplyComment { text, author, .. } => ThreadEdit::Reply {
            to: id,
            signature: sign(author.as_ref()),
            text: text.clone(),
        },
        Edit::ResolveComment { resolved, .. } => ThreadEdit::Resolve(id, *resolved),
        Edit::SetText { text, .. } => ThreadEdit::SetText(id, text.clone()),
        Edit::Delete { .. } => ThreadEdit::Remove(id),
        _ => return None,
    })
}

fn fields(prefix: &str, remark: &Remark) -> Map<String, Value> {
    let mut output = Map::new();
    output.insert("at".into(), format!("{prefix}{}", remark.id).into());
    output.insert("author".into(), remark.signature.author.clone().into());
    output.insert("created".into(), remark.signature.created.clone().into());
    output.insert("text".into(), remark.text.clone().into());
    output
}

/// Обсуждение внутри ответа о слайде или абзаце.
pub(super) fn value(prefix: &str, thread: &Thread) -> Map<String, Value> {
    let mut output = fields(prefix, &thread.remark);
    if thread.is_resolved {
        output.insert("resolved".into(), true.into());
    }
    if !thread.replies.is_empty() {
        let replies = thread.replies.iter();
        let replies: Vec<_> = replies.map(|reply| fields(prefix, reply)).collect();
        output.insert("replies".into(), json!(replies));
    }
    output
}

/// Одно высказывание по его адресу.
pub(super) fn describe(prefix: &str, thread: &Thread, remark: &Remark) -> Item {
    Item::new(
        format!("{prefix}{}", remark.id),
        "comment",
        remark.text.clone(),
    )
    .with("author", remark.signature.author.clone())
    .with("created", remark.signature.created.clone())
    .with("resolved", thread.is_resolved)
    .with("replies", thread.replies.len())
}

/// Новому высказыванию достаётся наибольший номер.
pub(super) fn newest<'a>(threads: impl Iterator<Item = &'a Thread>) -> Option<&'a Remark> {
    threads
        .flat_map(Thread::remarks)
        .max_by_key(|remark| remark.id)
}
