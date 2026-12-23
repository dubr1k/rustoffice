//! Примечания к тексту. Обсуждаемый фрагмент помечен в самом тексте, поэтому
//! он двигается, делится и удаляется вместе с ним.

use std::collections::BTreeMap;

use ro_comments::{CommentId, Remark, Signature, Thread, ThreadEdit, free_id};
use ro_i18n::Phrase;

use crate::{
    Document, EditError, Operation, Paragraph, ParagraphId, Position, Selection, TextFormat,
    WriterTransaction,
};

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Comment {
    pub thread: Thread,
    /// Абзац, где начиналось обсуждение. Нужен, когда у него нет своего
    /// текста. `None` — примечание стоит вне текста документа, например в
    /// сноске.
    pub paragraph: Option<ParagraphId>,
}

impl AsRef<Thread> for Comment {
    fn as_ref(&self) -> &Thread {
        &self.thread
    }
}

impl AsMut<Thread> for Comment {
    fn as_mut(&mut self) -> &mut Thread {
        &mut self.thread
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentEdit {
    /// Начинает обсуждение выделенного текста или слова у курсора.
    Add {
        signature: Signature,
        text: String,
    },
    Thread(ThreadEdit),
}

/// Начало первого и конец последнего помеченного участка.
pub type CommentRange = (Position, Position);

impl Document {
    /// Обсуждение, в котором лежит примечание или ответ.
    pub fn comment(&self, id: CommentId) -> Option<&Comment> {
        let mut known = self.comments.iter();
        known.find(|comment| comment.thread.find(id).is_some())
    }

    /// Обсуждаемый текст каждого примечания. Без текста записи нет.
    pub fn comment_ranges(&self) -> BTreeMap<CommentId, CommentRange> {
        let mut output = BTreeMap::new();
        if self.comments.is_empty() {
            return output;
        }
        for paragraph in self.paragraphs() {
            let mut start = 0;
            for run in paragraph.content.runs() {
                let from = Position::new(paragraph.id, start);
                start += run.len;
                let to = Position::new(paragraph.id, start);
                for id in &run.format.comments {
                    output.entry(*id).or_insert((from, to)).1 = to;
                }
            }
        }
        output
    }

    /// Абзац, у которого стоит примечание: где начинается его текст, а без
    /// текста — где он начинался.
    pub fn comment_place(
        &self,
        comment: &Comment,
        ranges: &BTreeMap<CommentId, CommentRange>,
    ) -> Option<ParagraphId> {
        match ranges.get(&comment.thread.id()) {
            Some((start, _)) => Some(start.paragraph),
            None => comment
                .paragraph
                .filter(|paragraph| self.index_of(*paragraph).is_ok()),
        }
    }

    pub fn edit_comments(
        &self,
        selection: &Selection,
        edit: &CommentEdit,
    ) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let mut comments = self.comments.clone();
        match edit {
            CommentEdit::Add { signature, text } => {
                let id = free_id(
                    comments.iter().map(|comment| &comment.thread),
                    &self.lane.range(),
                );
                let place = self.commented(selection)?;
                comments.push(Comment {
                    thread: Thread::new(Remark::new(id, signature, text)?),
                    paragraph: Some(self.ordered(&place).0.paragraph),
                });
                let mut operations = self.restyle_text(&place, |format| {
                    let at = format.comments.partition_point(|known| *known < id);
                    format.comments.insert(at, id);
                })?;
                operations.push(Operation::SetComments(comments));
                let label = Phrase::new("Новое примечание", "New comment");
                Ok(WriterTransaction::new(label, operations))
            }
            CommentEdit::Thread(edit) => {
                let label = ro_comments::edit(&mut comments, edit, &self.lane.range())?;
                let mut operations = Vec::new();
                if let ThreadEdit::Remove(id) = edit
                    && comments.len() < self.comments.len()
                {
                    for paragraph in self.paragraphs() {
                        operations.extend(unmark(paragraph, |known| known == *id)?);
                    }
                }
                if comments != self.comments {
                    operations.push(Operation::SetComments(comments));
                }
                Ok(WriterTransaction::new(label, operations))
            }
        }
    }

    /// Удаляет все обсуждения вместе с пометками в тексте.
    pub fn remove_comments(&self) -> Result<WriterTransaction, EditError> {
        self.check_body()?;
        let mut operations = Vec::new();
        for paragraph in self.paragraphs() {
            operations.extend(unmark(paragraph, |_| true)?);
        }
        if !self.comments.is_empty() {
            operations.push(Operation::SetComments(Vec::new()));
        }
        let label = Phrase::new("Удаление примечаний", "Delete comments");
        Ok(WriterTransaction::new(label, operations))
    }

    /// Обсуждаемое место. Без выделения это слово у курсора.
    pub(crate) fn commented(&self, selection: &Selection) -> Result<Selection, EditError> {
        let content = &self.paragraph(selection.head.paragraph)?.content;
        content.check_range(&(selection.head.offset..selection.head.offset))?;
        if !selection.is_caret() {
            return Ok(*selection);
        }
        let range = ro_text::word_at(content.text(), selection.head.offset);
        Ok(Selection::within(selection.head.paragraph, range))
    }

    pub(crate) fn swap_comments(&mut self, comments: &[Comment]) -> Operation {
        let old = std::mem::replace(&mut self.comments, comments.to_vec());
        Operation::SetComments(old)
    }
}

/// Снимает с текста абзаца пометки выбранных обсуждений.
fn unmark(
    paragraph: &Paragraph,
    is_gone: impl Fn(CommentId) -> bool,
) -> Result<Option<Operation>, EditError> {
    let has = |format: &TextFormat| format.comments.iter().any(|known| is_gone(*known));
    if !paragraph.content.runs().iter().any(|run| has(&run.format)) {
        return Ok(None);
    }
    let range = 0..paragraph.len();
    let content = paragraph.content.slice(range.clone())?;
    Ok(Some(Operation::Replace {
        paragraph: paragraph.id,
        range,
        with: content.restyle(|format| format.comments.retain(|known| !is_gone(*known))),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::WriterSession;

    fn signature() -> Signature {
        Signature {
            author: "Ира".into(),
            created: "2026-12-22T10:00:00Z".into(),
        }
    }

    fn add(session: &mut WriterSession, selection: Selection) {
        let edit = CommentEdit::Add {
            signature: signature(),
            text: "Уточнить".into(),
        };
        let edit = session.model().edit_comments(&selection, &edit).unwrap();
        session.commit(edit).unwrap();
    }

    #[test]
    fn a_comment_follows_its_text() {
        let document = Document::from_lines(["Выручка выросла вдвое", "Конец"]);
        let first = document.paragraphs()[0].id;
        let before = document.clone();
        let mut session = WriterSession::new(document);
        let word = "Выручка ".len().."Выручка выросла".len();
        // Без выделения обсуждают слово у курсора.
        let caret = Position::new(first, word.start + "вы".len());
        add(&mut session, Selection::caret(caret));
        let id = CommentId(1);
        let (from, to) = session.model().comment_ranges()[&id];
        assert_eq!((from.offset..to.offset), word);
        let start = Selection::caret(Position::new(first, 0));
        let typed = session.model().insert_text(&start, "За год\n").unwrap();
        session.commit(typed).unwrap();
        let (from, to) = session.model().comment_ranges()[&id];
        assert_ne!(from.paragraph, first);
        assert_eq!((from.offset..to.offset), word);
        assert!(session.undo());
        assert!(session.undo());
        assert_eq!(session.model().comments, before.comments);
        assert_eq!(session.model().paragraphs(), before.paragraphs());
    }

    #[test]
    fn removing_a_comment_clears_the_marks() {
        let document = Document::from_lines(["Один", "Два"]);
        let (a, b) = (document.paragraphs()[0].id, document.paragraphs()[1].id);
        let mut session = WriterSession::new(document);
        let both = Selection {
            anchor: Position::new(a, 0),
            head: Position::new(b, "Два".len()),
        };
        add(&mut session, both);
        let edit = CommentEdit::Thread(ThreadEdit::Remove(CommentId(1)));
        let edit = session.model().edit_comments(&both, &edit).unwrap();
        session.commit(edit).unwrap();
        assert!(session.model().comments.is_empty());
        let runs = session
            .model()
            .paragraphs()
            .iter()
            .flat_map(|p| p.content.runs());
        assert!(runs.into_iter().all(|run| run.format.comments.is_empty()));
    }
}
