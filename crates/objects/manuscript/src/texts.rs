//! Текст документа для сверки.

use crate::{Block, Manuscript, Piece};

impl Manuscript {
    /// Непустые абзацы документа и его сносок. По ним форматы проверяют
    /// записанный файл. Сноски идут в порядке упоминания.
    pub fn texts(&self) -> Vec<String> {
        let mut output = Vec::new();
        collect(&self.blocks, &mut output);
        let mut order = Vec::new();
        notes(&self.blocks, &mut order);
        for index in order {
            if let Some(note) = self.notes.get(index) {
                collect(&note.blocks, &mut output);
            }
        }
        output
    }

    /// Непустые абзацы колонтитулов.
    pub fn band_texts(&self) -> Vec<String> {
        let mut output = Vec::new();
        for section in &self.sections {
            for bands in [&section.headers, &section.footers] {
                for blocks in [&bands.every, &bands.first, &bands.even] {
                    collect(blocks.as_deref().unwrap_or_default(), &mut output);
                }
            }
        }
        output
    }
}

fn collect(blocks: &[Block], output: &mut Vec<String>) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => {
                let text = paragraph.text();
                if !text.trim().is_empty() {
                    output.push(text.trim().to_owned());
                }
            }
            Block::Table(table) => {
                let cells = table.rows.iter().flat_map(|row| &row.cells);
                cells.for_each(|cell| collect(&cell.blocks, output));
            }
        }
    }
}

/// Сноски в порядке упоминания: в RTF они лежат прямо в тексте.
fn notes(blocks: &[Block], output: &mut Vec<usize>) {
    for block in blocks {
        match block {
            Block::Paragraph(paragraph) => pieces(&paragraph.pieces, output),
            Block::Table(table) => {
                let cells = table.rows.iter().flat_map(|row| &row.cells);
                cells.for_each(|cell| notes(&cell.blocks, output));
            }
        }
    }
}

fn pieces(pieces: &[Piece], output: &mut Vec<usize>) {
    for piece in pieces {
        match piece {
            Piece::Note(index, _) => output.push(*index),
            Piece::Field(_, inner) | Piece::Link(_, inner) => self::pieces(inner, output),
            _ => {}
        }
    }
}
