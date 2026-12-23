//! Правка обсуждений слайда.

use ro_comments::{Remark, Thread, ThreadEdit, free_id};
use ro_i18n::Phrase;

use crate::comment::CORNER;
use crate::{
    Comment, CommentEdit, EditError, Operation, Presentation, Selection, SlideId, SlidesTransaction,
};

impl Presentation {
    /// Правит обсуждения слайда. У образцов и макетов примечаний не бывает.
    pub fn edit_comments(
        &self,
        id: SlideId,
        edit: &CommentEdit,
    ) -> Result<SlidesTransaction, EditError> {
        self.index_of(id)?;
        let slide = self.slide(id)?;
        let mut comments = slide.comments.clone();
        let label = match edit {
            CommentEdit::Add {
                shape,
                signature,
                text,
            } => {
                let own = shape.map(|shape| slide.shape(shape)).transpose()?;
                // В прежнем виде у примечания есть только место на слайде.
                let at = self.old_comments.then(|| {
                    own.map_or(CORNER, |shape| (shape.frame.x.max(0), shape.frame.y.max(0)))
                });
                let id = free_id(
                    comments.iter().map(|comment| &comment.thread),
                    &self.lane.range(),
                );
                comments.push(Comment {
                    thread: Thread::new(Remark::new(id, signature, text)?),
                    shape: shape.filter(|_| !self.old_comments),
                    at,
                });
                Phrase::new("Новое примечание", "New comment")
            }
            CommentEdit::Thread(ThreadEdit::Resolve(..)) if self.old_comments => {
                return Err(EditError::OldComments);
            }
            CommentEdit::Thread(edit) => {
                ro_comments::edit(&mut comments, edit, &self.lane.range())?
            }
        };
        let operations = match comments == slide.comments {
            true => Vec::new(),
            false => vec![Operation::SetComments {
                slide: id,
                comments,
            }],
        };
        Ok(SlidesTransaction::new(label, operations).select(Selection::slide(id)))
    }
}
