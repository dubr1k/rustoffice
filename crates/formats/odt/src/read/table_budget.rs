//! Оценка объёма таблиц после разворачивания повторяющихся строк и ячеек.

use ro_manuscript::{Block, Cell, Piece};

pub(super) struct Budget(Option<usize>);

impl Default for Budget {
    fn default() -> Self {
        Self(Some(ro_codecs::Limits::default().max_part_bytes as usize))
    }
}

impl Budget {
    pub fn exceeded(&self) -> bool {
        self.0.is_none()
    }

    pub fn reject(&mut self) {
        self.0 = None;
    }

    pub fn charge(&mut self, bytes: usize) -> bool {
        self.0 = self.0.and_then(|left| left.checked_sub(bytes));
        !self.exceeded()
    }

    pub fn cell(&mut self, cell: &Cell) -> bool {
        self.charge(size_of::<Cell>())
            && self.charge(size_of_val(cell.blocks.as_slice()))
            && cell.blocks.iter().all(|block| match block {
                Block::Paragraph(own) => self.pieces(&own.pieces),
                // Вложенные строки и ячейки посчитаны во время их чтения.
                Block::Table(_) => true,
            })
    }

    fn pieces(&mut self, pieces: &[Piece]) -> bool {
        self.charge(size_of_val(pieces))
            && pieces.iter().all(|piece| match piece {
                Piece::Text(text, _) => self.charge(text.len()),
                Piece::Field(code, inner) | Piece::Link(code, inner) => {
                    self.charge(code.len()) && self.pieces(inner)
                }
                _ => true,
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_manuscript::TextLook;

    #[test]
    fn repeated_field_results_consume_the_same_budget() {
        let pieces = [Piece::Field(
            "PAGE".into(),
            vec![Piece::Text("1".into(), TextLook::default())],
        )];
        let mut budget = Budget(Some(size_of::<Piece>() * 2 + 5));
        assert!(budget.pieces(&pieces));
        assert!(!budget.pieces(&pieces));
        assert!(budget.exceeded());
    }
}
