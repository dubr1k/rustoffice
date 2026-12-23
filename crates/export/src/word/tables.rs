//! Таблица заметки в таблицу Word.

use ro_markdown::{Block, BlockKind, CellAlignment};
use ro_writer::{
    Alignment, LineSpacing, Operation, Paragraph, ParagraphFormat, Place, Table, TableBorders,
    TableContent, TableLine,
};

use super::draft::Draft;
use super::text::Piece;

/// Пределы Word.
const MAX_COLUMNS: usize = 63;
const MAX_ROWS: usize = 32_767;
/// Наименьшая ширина столбца в двадцатых долях пункта.
const MIN_WIDTH: u32 = 200;
/// Длина текста, после которой столбец больше не расширяется.
const WIDE: usize = 40;

impl Draft<'_> {
    pub(super) fn table(&mut self, block: &Block, alignments: &[CellAlignment]) {
        let (rows, columns) = (block.children.len(), alignments.len());
        if rows == 0 || columns == 0 {
            return;
        }
        if rows > MAX_ROWS || columns > MAX_COLUMNS {
            return self.as_text(block);
        }
        if self.is_after_table {
            // Две таблицы подряд Word показывает одной.
            self.add(Piece::default(), None, ParagraphFormat::default());
        }
        let index = self.tables;
        let mut paragraphs = Vec::with_capacity(rows * columns);
        let mut row_lines = Vec::with_capacity(rows);
        for (row, line) in block.children.iter().enumerate() {
            let is_heading = line.kind == BlockKind::Row { header: true };
            row_lines.push(TableLine {
                is_heading,
                ..TableLine::default()
            });
            for (column, side) in alignments.iter().enumerate() {
                let inlines = line.children.get(column).map(|cell| &*cell.inlines);
                let mut piece = self.piece(inlines.unwrap_or_default());
                if is_heading {
                    piece = piece.bold();
                }
                let id = self.id();
                for (offset, later) in piece.later {
                    self.later.push((id, offset, later));
                }
                paragraphs.push(Paragraph {
                    place: Place::Cell {
                        table: index as u32,
                        row: row as u32,
                        column: column as u32,
                    },
                    format: ParagraphFormat {
                        alignment: match side {
                            CellAlignment::None => None,
                            CellAlignment::Left => Some(Alignment::Start),
                            CellAlignment::Center => Some(Alignment::Center),
                            CellAlignment::Right => Some(Alignment::End),
                        },
                        // Плотные строки, как в новой таблице Word.
                        space_before: Some(0),
                        space_after: Some(0),
                        line: Some(LineSpacing::Multiple(240)),
                        ..ParagraphFormat::default()
                    },
                    content: piece.text,
                    ..Paragraph::new(id, "")
                });
            }
        }
        let count = paragraphs.len();
        let table = Table {
            borders: TableBorders::Visible,
            rows: rows as u32,
            columns: columns as u32,
            widths: self.widths(block, columns),
            row_lines,
            column_lines: vec![TableLine::default(); columns],
            ..Table::default()
        };
        let content = TableContent {
            index,
            at: self.at,
            table,
            paragraphs,
        };
        self.operations
            .push(Operation::InsertTable(Box::new(content)));
        self.at += count;
        self.tables += 1;
        self.is_after_table = true;
    }

    /// Ширина страницы делится по длине самого длинного текста в столбце.
    fn widths(&self, block: &Block, columns: usize) -> Vec<u32> {
        let page = &self.base.last_section.page;
        let sides = page.margin_left.saturating_add(page.margin_right);
        let total = page.width.saturating_sub(sides);
        let mut lengths = vec![4_usize; columns];
        for row in &block.children {
            for (length, cell) in lengths.iter_mut().zip(&row.children) {
                let own = cell.text().chars().take(WIDE).count();
                *length = (*length).max(own);
            }
        }
        let sum: usize = lengths.iter().sum();
        let share = |length: &usize| {
            let width = u64::from(total) * *length as u64 / sum.max(1) as u64;
            (width as u32).max(MIN_WIDTH)
        };
        lengths.iter().map(share).collect()
    }

    /// Слишком большая таблица остаётся строками с табуляцией.
    fn as_text(&mut self, block: &Block) {
        self.has_losses = true;
        for row in &block.children {
            let cells: Vec<String> = row.children.iter().map(Block::text).collect();
            let line = ro_writer::Fragment::plain(&cells.join("\t"), Default::default());
            self.add(Piece::from(line), None, ParagraphFormat::default());
        }
    }
}
