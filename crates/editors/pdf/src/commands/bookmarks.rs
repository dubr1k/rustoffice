//! Закладки: добавить, назвать, сдвинуть, направить на другое место, удалить.

use ro_i18n::Phrase;

use crate::bookmark::{branch, previous};
use crate::{
    Bookmark, BookmarkId, BookmarkStep, Destination, Document, EditError, LinkTarget, Operation,
    PageSource, PdfTransaction, Point, Selection,
};

const MAX_BOOKMARKS: usize = 50_000;
/// Глубже не показывает ни одна программа.
const MAX_LEVEL: usize = 32;
const MAX_TITLE: usize = 1000;

/// Название одной строкой.
fn clean(title: &str) -> String {
    let symbols = title.chars().take(MAX_TITLE);
    symbols
        .map(|symbol| if symbol.is_control() { ' ' } else { symbol })
        .collect()
}

impl Document {
    fn bookmark_index(&self, id: BookmarkId) -> Result<usize, EditError> {
        if self.has_broken_bookmarks {
            return Err(EditError::BrokenBookmarks);
        }
        let mut known = self.bookmarks.iter();
        let found = known.position(|known| known.id == id);
        found.ok_or(EditError::UnknownBookmark(id))
    }

    /// Место для закладки. У новой пустой страницы нет ничего, по чему её
    /// можно узнать после перестановки.
    pub(super) fn destination(
        &self,
        page: usize,
        point: Option<Point>,
    ) -> Result<LinkTarget, EditError> {
        let page = self.page(page)?;
        if page.source == PageSource::Blank {
            return Err(EditError::BlankTarget);
        }
        let is_inside =
            |point: &Point| point.x.is_finite() && point.y.is_finite() && point.y <= page.height;
        if !point.as_ref().is_none_or(is_inside) {
            return Err(EditError::InvalidRegion);
        }
        Ok(LinkTarget::Place(Destination::new(page, point)))
    }

    fn set_bookmarks(label: Phrase, bookmarks: Vec<Bookmark>) -> PdfTransaction {
        PdfTransaction::single(label, Operation::SetBookmarks(bookmarks.into()))
    }

    /// Добавляет закладку. `inside` — последней внутри указанной, `after` —
    /// следом за указанной, без обеих — в конец верхнего уровня.
    pub fn add_bookmark(
        &self,
        title: &str,
        (page, point): (usize, Option<Point>),
        after: Option<BookmarkId>,
        inside: Option<BookmarkId>,
    ) -> Result<PdfTransaction, EditError> {
        if self.has_broken_bookmarks {
            return Err(EditError::BrokenBookmarks);
        }
        if self.bookmarks.len() >= MAX_BOOKMARKS {
            return Err(EditError::TooManyBookmarks);
        }
        let target = self.destination(page, point)?;
        let (at, level) = match (inside, after) {
            (Some(id), _) => {
                let parent = self.bookmark_index(id)?;
                let level = self.bookmarks[parent].level + 1;
                (branch(&self.bookmarks, parent).end, level)
            }
            (None, Some(id)) => {
                let known = self.bookmark_index(id)?;
                let level = self.bookmarks[known].level;
                (branch(&self.bookmarks, known).end, level)
            }
            (None, None) => (self.bookmarks.len(), 0),
        };
        if level >= MAX_LEVEL {
            return Err(EditError::TooManyBookmarks);
        }
        let mut output = self.bookmarks.to_vec();
        let added = Bookmark {
            id: self.next_bookmark(),
            level,
            title: clean(title),
            target: Some(target),
            is_open: true,
            origin: None,
        };
        output.insert(at, added);
        let label = Phrase::new("Закладка", "Bookmark");
        Ok(Self::set_bookmarks(label, output))
    }

    pub fn rename_bookmark(
        &self,
        id: BookmarkId,
        title: &str,
    ) -> Result<PdfTransaction, EditError> {
        let at = self.bookmark_index(id)?;
        let mut output = self.bookmarks.to_vec();
        output[at].title = clean(title);
        let label = Phrase::new("Название закладки", "Bookmark title");
        Ok(Self::set_bookmarks(label, output))
    }

    /// Направляет закладку на другое место.
    pub fn aim_bookmark(
        &self,
        id: BookmarkId,
        page: usize,
        point: Option<Point>,
    ) -> Result<PdfTransaction, EditError> {
        let at = self.bookmark_index(id)?;
        let mut output = self.bookmarks.to_vec();
        output[at].target = Some(self.destination(page, point)?);
        let label = Phrase::new("Место закладки", "Bookmark destination");
        Ok(Self::set_bookmarks(label, output))
    }

    /// Удаляет закладку вместе с вложенными.
    pub fn remove_bookmark(&self, id: BookmarkId) -> Result<PdfTransaction, EditError> {
        let at = self.bookmark_index(id)?;
        let mut output = self.bookmarks.to_vec();
        output.drain(branch(&self.bookmarks, at));
        let label = Phrase::new("Удаление закладки", "Delete bookmark");
        Ok(Self::set_bookmarks(label, output))
    }

    pub fn can_step(&self, id: BookmarkId, step: BookmarkStep) -> bool {
        self.stepped(id, step).is_ok()
    }

    pub fn step_bookmark(
        &self,
        id: BookmarkId,
        step: BookmarkStep,
    ) -> Result<PdfTransaction, EditError> {
        let label = Phrase::new("Порядок закладок", "Bookmark order");
        Ok(Self::set_bookmarks(label, self.stepped(id, step)?))
    }

    fn stepped(&self, id: BookmarkId, step: BookmarkStep) -> Result<Vec<Bookmark>, EditError> {
        let at = self.bookmark_index(id)?;
        let known = &self.bookmarks;
        let own = branch(known, at);
        let level = known[at].level;
        let nowhere = EditError::NoRoom;
        let mut output = known.to_vec();
        match step {
            BookmarkStep::Up => {
                let before = previous(known, at).ok_or(nowhere)?;
                output[before..own.end].rotate_left(at - before);
            }
            BookmarkStep::Down => {
                let next = known.get(own.end).filter(|next| next.level == level);
                next.ok_or(nowhere)?;
                let next = branch(known, own.end);
                output[at..next.end].rotate_left(own.len());
            }
            BookmarkStep::Inside => {
                previous(known, at).ok_or(EditError::NoRoom)?;
                let deepest = known[own.clone()].iter().map(|one| one.level).max();
                if deepest.is_some_and(|deepest| deepest + 1 >= MAX_LEVEL) {
                    return Err(nowhere);
                }
                output[own].iter_mut().for_each(|one| one.level += 1);
            }
            BookmarkStep::Outside => {
                let mut outer = known[..at].iter();
                let parent = outer.rposition(|one| one.level < level).ok_or(nowhere)?;
                let end = branch(known, parent).end;
                let count = own.len();
                output[own].iter_mut().for_each(|one| one.level -= 1);
                output[at..end].rotate_left(count);
            }
        }
        Ok(output)
    }
}

impl Selection {
    /// Верхняя точка выделенной области: к ней ведёт новая закладка.
    pub fn top(&self) -> Option<Point> {
        let region = self.region?;
        Some(Point {
            x: region.x,
            y: region.y,
        })
    }
}
