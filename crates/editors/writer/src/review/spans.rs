//! Исправления в порядке документа.

use crate::{Document, Position, RevisionKind, RevisionMark, Selection};

/// Соседние правки одного автора и вида: для читателя это одно исправление.
#[derive(Debug, Clone, PartialEq)]
pub struct Revised {
    /// Первая из них.
    pub mark: RevisionMark,
    pub start: Position,
    pub end: Position,
    /// Исправлен и конец последнего абзаца.
    pub with_end: bool,
}

impl Revised {
    pub fn selection(&self) -> Selection {
        Selection {
            anchor: self.start,
            head: self.end,
        }
    }
}

impl Document {
    pub fn revisions(&self) -> Vec<Revised> {
        let mut output: Vec<Revised> = Vec::new();
        let mut is_open = false;
        let mut add = |mark: Option<&RevisionMark>, start, end, with_end| {
            let Some(mark) = mark else {
                is_open = false;
                return;
            };
            match output.last_mut() {
                Some(last)
                    if is_open
                        && last.mark.kind == mark.kind
                        && last.mark.author == mark.author =>
                {
                    last.end = end;
                    last.with_end = with_end;
                }
                _ => output.push(Revised {
                    mark: mark.clone(),
                    start,
                    end,
                    with_end,
                }),
            }
            is_open = true;
        };
        for paragraph in self.paragraphs() {
            let mut at = 0;
            for run in paragraph.content.runs() {
                let start = Position::new(paragraph.id, at);
                at += run.len;
                let end = Position::new(paragraph.id, at);
                add(run.format.revision.as_ref(), start, end, false);
            }
            let end = Position::new(paragraph.id, at);
            add(paragraph.mark.as_ref(), end, end, true);
        }
        output
    }

    fn place_key(&self, at: Position) -> (usize, usize) {
        (self.index_of(at.paragraph).unwrap_or(0), at.offset)
    }

    /// Исправление у курсора или в начале выделения.
    pub fn revision_at(&self, selection: &Selection) -> Option<Revised> {
        let at = self.place_key(self.ordered(selection).0);
        let mut touching = self
            .revisions()
            .into_iter()
            .skip_while(|known| self.place_key(known.end) < at)
            .take_while(|known| self.place_key(known.start) <= at);
        let first = touching.next()?;
        // На стыке двух исправлений важнее то, что начинается за курсором.
        let next = touching.next();
        Some(match self.place_key(first.end) == at {
            true => next.unwrap_or(first),
            false => first,
        })
    }

    /// Следующее или предыдущее исправление по кругу.
    pub fn next_revision(&self, selection: &Selection, is_back: bool) -> Option<Revised> {
        let all = self.revisions();
        let (start, end) = self.ordered(selection);
        let found = match is_back {
            true => {
                let start = self.place_key(start);
                all.iter()
                    .rfind(|known| self.place_key(known.start) < start)
                    .or(all.last())
            }
            false => {
                let is_caret = selection.is_caret();
                let end = self.place_key(end);
                all.iter()
                    .find(|known| {
                        let start = self.place_key(known.start);
                        start > end || (start == end && !is_caret)
                    })
                    .or(all.first())
            }
        };
        found.cloned()
    }

    /// Число исправлений каждого вида: вставки и удаления.
    pub fn count_revisions(&self) -> (usize, usize) {
        let all = self.revisions();
        let inserted = all
            .iter()
            .filter(|known| known.mark.kind == RevisionKind::Inserted)
            .count();
        (inserted, all.len() - inserted)
    }
}
