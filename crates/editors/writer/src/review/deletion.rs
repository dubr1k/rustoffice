//! Удаление при записи исправлений.

use super::rebuild::{End, Part, Rebuilt};
use crate::{Document, EditError, OBJECT, Operation, Position, RevisionKind, RevisionMark};

impl Document {
    /// Помечает отрезок удалённым. Свои вставки исчезают сразу: до
    /// рецензента они не дошли.
    pub(crate) fn mark_deleted(
        &self,
        start: Position,
        end: Position,
    ) -> Result<Rebuilt, EditError> {
        self.check_field_edges(start, end)?;
        let first = self.index_of(start.paragraph)?;
        let last = self.index_of(end.paragraph)?;
        let mark = self.deletion_mark(start, end)?;
        let change = |known: Option<&RevisionMark>| self.struck(known, &mark);
        let mut parts = Vec::with_capacity(last - first + 1);
        for index in first..=last {
            let paragraph = &self.paragraphs()[index];
            let from = if index == first { start.offset } else { 0 };
            let to = if index == last {
                end.offset
            } else {
                paragraph.len()
            };
            // Границы ячеек и разделов исправлением не удалить.
            let finish = if index < last && self.joins_next(index) {
                change(paragraph.mark.as_ref()).map_or(End::Join, End::Keep)
            } else {
                End::Keep(paragraph.mark.clone())
            };
            parts.push(Part::new(self, index, from..to, finish, change)?);
        }
        self.rebuild(parts)
    }

    /// Пометка удаления. Рядом со своим удалением она его продолжает.
    fn deletion_mark(&self, start: Position, end: Position) -> Result<RevisionMark, EditError> {
        let before = self
            .paragraph(start.paragraph)?
            .content
            .slice(0..start.offset)?;
        let after = self.paragraph(end.paragraph)?;
        let near = [
            before.runs().last().map(|run| run.format.clone()),
            Some(after.content.format_after(end.offset)),
        ];
        let near = near.into_iter().flatten();
        let known = near
            .filter_map(|format| format.revision)
            .find(|mark| mark.kind == RevisionKind::Deleted && mark.continues(&self.reviewer));
        Ok(match known {
            Some(mark) => RevisionMark {
                beneath: None,
                ..mark
            },
            None => self.fresh_mark(RevisionKind::Deleted),
        })
    }

    fn struck(
        &self,
        known: Option<&RevisionMark>,
        mark: &RevisionMark,
    ) -> Option<Option<RevisionMark>> {
        match known {
            None => Some(Some(mark.clone())),
            Some(known) if known.kind == RevisionKind::Deleted => Some(Some(known.clone())),
            Some(known) if known.author == self.reviewer.author => None,
            Some(known) => Some(Some(RevisionMark {
                beneath: Some(Box::new(known.clone())),
                ..mark.clone()
            })),
        }
    }

    /// Помечает удалёнными отдельные знаки, например все знаки одной сноски.
    pub(crate) fn mark_symbols(&self, places: &[Position]) -> Result<Vec<Operation>, EditError> {
        let mut document = self.clone();
        let mut output = Vec::new();
        for at in places.iter().rev() {
            let end = Position::new(at.paragraph, at.offset + OBJECT.len_utf8());
            let step = document.mark_deleted(*at, end)?.operations;
            for operation in &step {
                document.run(operation)?;
            }
            output.extend(step);
        }
        Ok(output)
    }
}
