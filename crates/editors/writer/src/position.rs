use std::ops::Range;

use crate::ParagraphId;

/// Место в тексте: абзац и смещение в байтах UTF-8.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct Position {
    pub paragraph: ParagraphId,
    pub offset: usize,
}

impl Position {
    pub fn new(paragraph: ParagraphId, offset: usize) -> Self {
        Self { paragraph, offset }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, Default, serde::Serialize, serde::Deserialize,
)]
pub struct Selection {
    pub anchor: Position,
    /// Подвижный конец, здесь стоит курсор.
    pub head: Position,
}

impl Selection {
    pub fn caret(position: Position) -> Self {
        Self {
            anchor: position,
            head: position,
        }
    }

    pub fn within(paragraph: ParagraphId, range: Range<usize>) -> Self {
        Self {
            anchor: Position::new(paragraph, range.start),
            head: Position::new(paragraph, range.end),
        }
    }

    pub fn is_caret(&self) -> bool {
        self.anchor == self.head
    }
}
