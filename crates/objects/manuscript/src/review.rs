//! Документ после принятия или отклонения исправлений.

use crate::{Block, Manuscript, Piece, RevisionKind};

impl Manuscript {
    /// Оставляет текст одного вида и снимает пометки: вставленный — все
    /// исправления приняты, удалённый — отклонены.
    pub fn keep(&mut self, kind: RevisionKind) {
        blocks(&mut self.blocks, kind);
        for note in &mut self.notes {
            blocks(&mut note.blocks, kind);
        }
        for section in &mut self.sections {
            for bands in [&mut section.headers, &mut section.footers] {
                for band in [&mut bands.every, &mut bands.first, &mut bands.even] {
                    blocks(band.as_deref_mut().unwrap_or_default(), kind);
                }
            }
        }
    }
}

fn blocks(blocks: &mut [Block], kind: RevisionKind) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => pieces(&mut paragraph.pieces, kind),
            Block::Table(table) => {
                for cell in table.rows.iter_mut().flat_map(|row| &mut row.cells) {
                    self::blocks(&mut cell.blocks, kind);
                }
            }
        }
    }
}

fn pieces(pieces: &mut Vec<Piece>, kind: RevisionKind) {
    pieces.retain_mut(|piece| match piece {
        Piece::Text(_, look) | Piece::Note(_, look) => {
            let revision = look.revision.take();
            revision.is_none_or(|revision| revision.kind == kind)
        }
        Piece::Field(_, inner) | Piece::Link(_, inner) => {
            self::pieces(inner, kind);
            true
        }
        _ => true,
    });
}
