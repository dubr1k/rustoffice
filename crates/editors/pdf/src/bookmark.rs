//! Закладки документа. Они хранятся списком сверху вниз, вложенность задаёт
//! уровень.

use std::fmt;
use std::ops::Range;

use crate::{Document, LinkTarget};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize,
)]
pub struct BookmarkId(pub u32);

impl fmt::Display for BookmarkId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "b{}", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Bookmark {
    pub id: BookmarkId,
    /// 0 — верхний уровень. Больше уровня предыдущей не более чем на единицу.
    pub level: usize,
    pub title: String,
    /// `None` — закладка никуда не ведёт, обычно это заголовок группы.
    pub target: Option<LinkTarget>,
    /// Показаны ли вложенные закладки сразу после открытия файла.
    pub is_open: bool,
    /// Номер объекта в исходном файле. У новых закладок его нет.
    pub origin: Option<(u32, u16)>,
}

/// Куда сдвинуть закладку вместе с вложенными.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BookmarkStep {
    Up,
    Down,
    /// Внутрь предыдущей.
    Inside,
    /// На уровень выше, сразу после прежней родительской.
    Outside,
}

impl Document {
    pub fn bookmark(&self, id: BookmarkId) -> Option<&Bookmark> {
        self.bookmarks.iter().find(|known| known.id == id)
    }

    /// Номер, который получит следующая новая закладка.
    pub fn next_bookmark(&self) -> BookmarkId {
        let known = self.bookmarks.iter().map(|known| known.id.0);
        BookmarkId(self.lane.next(known.chain([0])))
    }
}

/// Закладка `at` и все вложенные в неё.
pub(crate) fn branch(bookmarks: &[Bookmark], at: usize) -> Range<usize> {
    let level = bookmarks[at].level;
    let inner = bookmarks[at + 1..].iter();
    let count = inner.take_while(|known| known.level > level).count();
    at..at + 1 + count
}

/// Предыдущая закладка того же уровня в той же группе.
pub(crate) fn previous(bookmarks: &[Bookmark], at: usize) -> Option<usize> {
    let level = bookmarks[at].level;
    let found = bookmarks[..at]
        .iter()
        .rposition(|known| known.level <= level)?;
    (bookmarks[found].level == level).then_some(found)
}
