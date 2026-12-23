//! Заметка Markdown: разметка становится фрагментом и обратно.

mod read;
mod write;

use ro_excerpt::{Block, Excerpt, Piece};
use ro_markdown::{EditError, MarkdownSession};

use crate::steps::Steps;

pub(crate) use read::copy;

pub(crate) fn paste(session: &mut MarkdownSession, excerpt: &Excerpt) -> Result<usize, EditError> {
    let source = session.model().text();
    let range = session.selection().range();
    let (before, after) = (&source[..range.start], &source[range.end..]);
    let mut text = write::write(excerpt);
    if !write::is_inline(excerpt) {
        // Блоки отделяет от прежнего текста пустая строка.
        let lines = |text: &str| text.chars().take_while(|c| *c == '\n').count();
        let above = before.chars().rev().take_while(|c| *c == '\n').count();
        if !before.is_empty() {
            text.insert_str(0, &"\n".repeat(2_usize.saturating_sub(above)));
        }
        if !after.is_empty() {
            text.push_str(&"\n".repeat(2_usize.saturating_sub(lines(after))));
        }
    }
    let mut steps = Steps::new(session);
    let edit = steps.model().insert_text(session.selection(), &text);
    steps.run(edit)?;
    steps.finish(session);
    let paragraphs = excerpt.blocks.iter().flat_map(|block| match block {
        Block::Paragraph(paragraph) => vec![paragraph],
        Block::Table(table) => {
            let cells = table.rows.iter().flatten();
            cells.flat_map(|cell| &cell.paragraphs).collect()
        }
    });
    let pieces = paragraphs.flat_map(|paragraph| &paragraph.pieces);
    // Рисунок в заметке — это отдельный файл, из буфера его взять неоткуда.
    Ok(pieces
        .filter(|piece| matches!(piece, Piece::Picture(_)))
        .count())
}
