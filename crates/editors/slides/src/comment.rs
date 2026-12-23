//! Примечания к слайду: обсуждение с ответами, привязанное к слайду или фигуре.

use ro_comments::{CommentId, Remark, Signature, Thread, ThreadEdit};

use crate::{EMU_PER_POINT, Shape, ShapeId, Slide};

#[derive(Debug, Clone, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct Comment {
    pub thread: Thread,
    /// Фигура, к которой относится примечание. Без неё — ко всему слайду.
    pub shape: Option<ShapeId>,
    /// Место значка в EMU: от угла фигуры, а без неё — от угла слайда.
    pub at: Option<(i64, i64)>,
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

impl Comment {
    /// Фигура, которая ещё есть на слайде. Примечание к удалённой фигуре
    /// относится ко всему слайду.
    pub fn anchor<'a>(&self, slide: &'a Slide) -> Option<&'a Shape> {
        slide.shape(self.shape?).ok()
    }

    /// Точка слайда, у которой стоит значок.
    pub fn place(&self, slide: &Slide) -> (i64, i64) {
        let (x, y) = self.at.unwrap_or_default();
        match self.anchor(slide) {
            Some(shape) if self.at.is_none() => (shape.frame.x + shape.frame.width, shape.frame.y),
            Some(shape) => (
                shape.frame.x.saturating_add(x),
                shape.frame.y.saturating_add(y),
            ),
            None => (x, y),
        }
    }
}

/// Место нового примечания без фигуры в файлах прежнего вида.
pub(crate) const CORNER: (i64, i64) = (4 * EMU_PER_POINT, 4 * EMU_PER_POINT);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CommentEdit {
    Add {
        shape: Option<ShapeId>,
        signature: Signature,
        text: String,
    },
    Thread(ThreadEdit),
}

impl Slide {
    /// Обсуждение, в котором лежит примечание или ответ.
    pub fn comment(&self, id: CommentId) -> Option<&Comment> {
        let mut known = self.comments.iter();
        known.find(|comment| comment.thread.find(id).is_some())
    }

    pub fn remark(&self, id: CommentId) -> Option<&Remark> {
        self.comment(id)?.thread.find(id)
    }
}
