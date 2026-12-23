//! Уравнения для форматов, где им нет места.

use crate::{Block, Manuscript, Piece, TextLook};

impl Manuscript {
    /// Заменяет уравнения их строчной записью. `true` — уравнения были.
    pub fn flatten_equations(&mut self) -> bool {
        let mut has_any = blocks(&mut self.blocks);
        for note in &mut self.notes {
            has_any |= blocks(&mut note.blocks);
        }
        for comment in &mut self.comments {
            has_any |= blocks(&mut comment.blocks);
        }
        for section in &mut self.sections {
            for bands in [&mut section.headers, &mut section.footers] {
                for own in [&mut bands.every, &mut bands.first, &mut bands.even] {
                    has_any |= own.as_mut().is_some_and(|own| blocks(own));
                }
            }
        }
        has_any
    }
}

fn blocks(all: &mut [Block]) -> bool {
    let mut has_any = false;
    for block in all {
        match block {
            Block::Paragraph(paragraph) => has_any |= pieces(&mut paragraph.pieces),
            Block::Table(table) => {
                for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
                    has_any |= blocks(&mut cell.blocks);
                }
            }
        }
    }
    has_any
}

fn pieces(all: &mut Vec<Piece>) -> bool {
    let is_equation = |piece: &Piece| matches!(piece, Piece::Equation(..));
    let mut has_any = all.iter().any(is_equation);
    if has_any {
        for piece in std::mem::take(all) {
            match piece {
                // Соседний текст одного оформления должен слиться, как при чтении.
                Piece::Equation(equation, _) => {
                    crate::push(all, &equation.to_string(), &TextLook::default());
                }
                Piece::Text(text, look) => crate::push(all, &text, &look),
                piece => all.push(piece),
            }
        }
    }
    for piece in all {
        if let Piece::Field(_, inner) | Piece::Link(_, inner) = piece {
            has_any |= pieces(inner);
        }
    }
    has_any
}
