//! Соответствие мест документа и его вида без исправлений.

use super::resolve::settled;
use crate::{Document, Paragraph, Position, RevisionMark};

/// Как показывать исправления.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum ReviewView {
    /// Весь текст с пометками.
    #[default]
    Markup,
    /// Все исправления приняты.
    Final,
    /// Все исправления отклонены.
    Original,
}

impl ReviewView {
    /// Принятие или отклонение всех исправлений, которое даёт этот вид.
    pub fn accepts(self) -> Option<bool> {
        match self {
            Self::Markup => None,
            Self::Final => Some(true),
            Self::Original => Some(false),
        }
    }
}

fn is_kept(mark: Option<&RevisionMark>, accept: bool) -> bool {
    mark.is_none_or(|mark| settled(mark, accept, &|_| true).is_some())
}

/// Части текста: длина и остаётся ли она в этом виде.
fn pieces(paragraph: &Paragraph, accept: bool) -> impl Iterator<Item = (usize, bool)> {
    let runs = paragraph.content.runs().iter();
    runs.map(move |run| (run.len, is_kept(run.format.revision.as_ref(), accept)))
}

impl Document {
    /// Место документа по месту в виде без исправлений.
    pub fn place_behind(&self, accept: bool, shown: Position) -> Position {
        let Ok(first) = self.index_of(shown.paragraph) else {
            return shown;
        };
        let mut left = shown.offset;
        for paragraph in &self.paragraphs()[first..] {
            let mut at = 0;
            for (length, is_kept) in pieces(paragraph, accept) {
                if is_kept {
                    if left <= length {
                        return Position::new(paragraph.id, at + left);
                    }
                    left -= length;
                }
                at += length;
            }
            // Дальше идёт текст только того абзаца, который соединён с этим.
            if left == 0 || is_kept(paragraph.mark.as_ref(), accept) {
                return Position::new(paragraph.id, at);
            }
        }
        shown
    }

    /// Место в виде без исправлений, пока абзац не соединён с предыдущим.
    pub fn place_shown(&self, accept: bool, at: Position) -> Option<Position> {
        let paragraph = self.paragraph(at.paragraph).ok()?;
        let (mut start, mut offset) = (0, 0);
        for (length, is_kept) in pieces(paragraph, accept) {
            if is_kept {
                offset += at.offset.clamp(start, start + length) - start;
            }
            start += length;
        }
        Some(Position::new(at.paragraph, offset))
    }
}
