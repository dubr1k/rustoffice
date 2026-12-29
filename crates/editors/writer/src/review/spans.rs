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

/// Заимствуем метку до выдачи результата. Для счётчика и перехода к одной
/// правке не нужно копировать авторов, даты и вложенные вставки всех остальных.
#[derive(Clone, Copy)]
struct Span<'a> {
    mark: &'a RevisionMark,
    start: Position,
    end: Position,
    with_end: bool,
}

impl Span<'_> {
    fn owned(self) -> Revised {
        Revised {
            mark: self.mark.clone(),
            start: self.start,
            end: self.end,
            with_end: self.with_end,
        }
    }
}

impl Document {
    fn spans(&self) -> impl Iterator<Item = Span<'_>> {
        let mut parts = self
            .paragraphs()
            .iter()
            .flat_map(|p| {
                let mut at = 0;
                let runs = p.content.runs().iter().map(move |run| {
                    let start = Position::new(p.id, at);
                    at += run.len;
                    run.format.revision.as_ref().map(|mark| Span {
                        mark,
                        start,
                        end: Position::new(p.id, at),
                        with_end: false,
                    })
                });
                let end = Position::new(p.id, p.len());
                runs.chain(std::iter::once(p.mark.as_ref().map(|mark| Span {
                    mark,
                    start: end,
                    end,
                    with_end: true,
                })))
            })
            .peekable();
        std::iter::from_fn(move || {
            let mut span = parts.by_ref().flatten().next()?;
            while let Some(Some(next)) = parts.peek() {
                if next.mark.kind != span.mark.kind || next.mark.author != span.mark.author {
                    break;
                }
                span.end = next.end;
                span.with_end = next.with_end;
                parts.next();
            }
            Some(span)
        })
    }

    pub fn revisions(&self) -> Vec<Revised> {
        self.spans().map(Span::owned).collect()
    }

    fn place_key(&self, at: Position) -> (usize, usize) {
        (self.index_of(at.paragraph).unwrap_or(0), at.offset)
    }

    /// Исправление у курсора или в начале выделения.
    pub fn revision_at(&self, selection: &Selection) -> Option<Revised> {
        let at = self.place_key(self.ordered(selection).0);
        let mut touching = self
            .spans()
            .skip_while(|known| self.place_key(known.end) < at)
            .take_while(|known| self.place_key(known.start) <= at);
        let first = touching.next()?;
        // На стыке двух исправлений важнее то, что начинается за курсором.
        let found = if self.place_key(first.end) == at {
            touching.next().unwrap_or(first)
        } else {
            first
        };
        Some(found.owned())
    }

    /// Следующее или предыдущее исправление по кругу.
    pub fn next_revision(&self, selection: &Selection, is_back: bool) -> Option<Revised> {
        let (start, end) = self.ordered(selection);
        let mut all = self.spans().peekable();
        let first = *all.peek()?;
        let found = if is_back {
            let start = self.place_key(start);
            let mut previous = None;
            while let Some(known) = all.peek() {
                if self.place_key(known.start) >= start {
                    break;
                }
                previous = all.next();
            }
            previous.or_else(|| all.last())?
        } else {
            let is_caret = selection.is_caret();
            let end = self.place_key(end);
            all.find(|known| {
                let start = self.place_key(known.start);
                start > end || (start == end && !is_caret)
            })
            .unwrap_or(first)
        };
        Some(found.owned())
    }

    /// Число исправлений каждого вида: вставки и удаления.
    pub fn count_revisions(&self) -> (usize, usize) {
        self.spans()
            .fold((0, 0), |(adds, removes), span| match span.mark.kind {
                RevisionKind::Inserted => (adds + 1, removes),
                RevisionKind::Deleted => (adds, removes + 1),
            })
    }
}
