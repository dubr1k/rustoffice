//! Правка обсуждений, одинаковая во всех редакторах.

use std::ops::Range;

use ro_i18n::Phrase;

use crate::thread::{body, free_id};
use crate::{CommentError, CommentId, Remark, Signature, Thread};

/// Правка начатого обсуждения. Номер ответа вместо номера примечания указывает
/// на то же обсуждение.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ThreadEdit {
    Reply {
        to: CommentId,
        signature: Signature,
        text: String,
    },
    SetText(CommentId, String),
    Resolve(CommentId, bool),
    /// Удаляет ответ или примечание вместе с ответами.
    Remove(CommentId),
}

/// Выполняет правку и возвращает её название для истории. Новый ответ получает
/// номер из промежутка `range`.
pub fn edit<T>(
    comments: &mut Vec<T>,
    edit: &ThreadEdit,
    range: &Range<u32>,
) -> Result<Phrase, CommentError>
where
    T: AsRef<Thread> + AsMut<Thread>,
{
    match edit {
        ThreadEdit::Reply {
            to,
            signature,
            text,
        } => {
            let id = free_id(comments.iter().map(AsRef::as_ref), range);
            let reply = Remark::new(id, signature, text)?;
            thread(comments, *to)?.replies.push(reply);
            Ok(Phrase::new("Ответ на примечание", "Reply to comment"))
        }
        ThreadEdit::SetText(id, text) => {
            let text = body(text)?;
            let mut remarks = thread(comments, *id)?.remarks_mut();
            if let Some(remark) = remarks.find(|remark| remark.id == *id) {
                remark.text = text;
            }
            Ok(Phrase::new("Текст примечания", "Comment text"))
        }
        ThreadEdit::Resolve(id, is_resolved) => {
            thread(comments, *id)?.is_resolved = *is_resolved;
            Ok(match is_resolved {
                true => Phrase::new("Примечание решено", "Resolve comment"),
                false => Phrase::new("Примечание открыто снова", "Reopen comment"),
            })
        }
        ThreadEdit::Remove(id) => {
            let known = thread(comments, *id)?;
            match known.id() == *id {
                true => comments.retain(|comment| comment.as_ref().id() != *id),
                false => known.replies.retain(|reply| reply.id != *id),
            }
            Ok(Phrase::new("Удаление примечания", "Delete comment"))
        }
    }
}

fn thread<T: AsMut<Thread>>(
    comments: &mut [T],
    id: CommentId,
) -> Result<&mut Thread, CommentError> {
    let mut threads = comments.iter_mut().map(AsMut::as_mut);
    let found = threads.find(|thread| thread.find(id).is_some());
    found.ok_or(CommentError::Unknown(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    const IDS: Range<u32> = 0..1000;

    impl AsRef<Thread> for Thread {
        fn as_ref(&self) -> &Thread {
            self
        }
    }

    impl AsMut<Thread> for Thread {
        fn as_mut(&mut self) -> &mut Thread {
            self
        }
    }

    fn sign(author: &str) -> Signature {
        Signature {
            author: author.into(),
            created: "2026-12-22T10:00:00Z".into(),
        }
    }

    #[test]
    fn a_reply_joins_its_thread_and_leaves_with_it() {
        let first = Remark::new(CommentId(1), &sign(""), " Проверить\r\nсумму ").unwrap();
        assert_eq!(first.signature.author, "RustOffice");
        assert_eq!(first.text, "Проверить\nсумму");
        let mut all = vec![Thread::new(first)];
        let reply = |to| ThreadEdit::Reply {
            to: CommentId(to),
            signature: sign("Ира"),
            text: "Готово".into(),
        };
        edit(&mut all, &reply(1), &IDS).unwrap();
        // Ответ на ответ остаётся в том же обсуждении.
        edit(&mut all, &reply(2), &IDS).unwrap();
        assert_eq!(all[0].replies.len(), 2);
        edit(&mut all, &ThreadEdit::Remove(CommentId(2)), &IDS).unwrap();
        assert_eq!(all[0].replies[0].id, CommentId(3));
        let empty = ThreadEdit::SetText(CommentId(3), " \n".into());
        assert_eq!(
            edit(&mut all, &empty, &(0..u32::MAX)),
            Err(CommentError::Empty)
        );
        edit(&mut all, &ThreadEdit::Remove(CommentId(1)), &IDS).unwrap();
        let gone = ThreadEdit::Resolve(CommentId(1), true);
        let unknown = CommentError::Unknown(CommentId(1));
        assert_eq!(edit(&mut all, &gone, &(0..u32::MAX)), Err(unknown));
    }
}
