//! Фрагмент документа без привязки к редактору: абзацы, списки, таблицы и
//! рисунки с оформлением, которое понимают все. Через него содержимое
//! переходит между редакторами и другими программами.

use std::sync::Arc;

/// Пустые свойства означают «как в месте вставки».
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    /// Моноширинный текст программы.
    pub code: bool,
    pub script: Option<Script>,
    /// Кегль в пунктах.
    pub size: Option<f32>,
    pub color: Option<[u8; 3]>,
    pub background: Option<[u8; 3]>,
    pub font: Option<String>,
    /// Адрес ссылки. Открывается только по действию пользователя.
    pub link: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Script {
    Above,
    Below,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub data: Arc<[u8]>,
    pub description: String,
    /// Ширина и высота в пунктах.
    pub size: Option<(f32, f32)>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Текст с переводами строк внутри абзаца.
    Text(String, Look),
    Picture(Picture),
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Kind {
    #[default]
    Plain,
    /// Уровень от 1 до 6.
    Heading(u8),
    Quote,
    Code,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Align {
    Start,
    Center,
    End,
    Justify,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Item {
    /// Уровень с нуля.
    pub level: u8,
    pub is_numbered: bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    pub kind: Kind,
    pub item: Option<Item>,
    pub align: Option<Align>,
    pub pieces: Vec<Piece>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cell {
    pub paragraphs: Vec<Paragraph>,
    /// Сколько столбцов и строк занимает ячейка.
    pub columns: u32,
    pub rows: u32,
    pub fill: Option<[u8; 3]>,
    pub is_heading: bool,
}

impl Default for Cell {
    fn default() -> Self {
        Self {
            paragraphs: Vec::new(),
            columns: 1,
            rows: 1,
            fill: None,
            is_heading: false,
        }
    }
}

/// Строки содержат только начала ячеек: места под объединёнными пропущены.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub rows: Vec<Vec<Cell>>,
}

/// Ячейка на своём месте.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed<'a> {
    pub row: usize,
    pub column: usize,
    pub cell: &'a Cell,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Excerpt {
    pub blocks: Vec<Block>,
}

impl Look {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }
}

impl Paragraph {
    /// Текст без рисунков.
    pub fn text(&self) -> String {
        let texts = self.pieces.iter().filter_map(|piece| match piece {
            Piece::Text(text, _) => Some(text.as_str()),
            Piece::Picture(_) => None,
        });
        texts.collect()
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.iter().all(|piece| match piece {
            Piece::Text(text, _) => text.is_empty(),
            Piece::Picture(_) => false,
        })
    }

    /// Одно ли это оформление символов без свойств абзаца.
    pub fn is_inline(&self) -> bool {
        self.kind == Kind::Plain && self.item.is_none() && self.align.is_none()
    }

    /// Добавляет текст и сливает его с соседним в том же оформлении.
    pub fn push(&mut self, text: &str, look: &Look) {
        if text.is_empty() {
            return;
        }
        match self.pieces.last_mut() {
            Some(Piece::Text(last, own)) if own == look => last.push_str(text),
            _ => self.pieces.push(Piece::Text(text.to_owned(), look.clone())),
        }
    }
}

impl Cell {
    pub fn text(&self) -> String {
        let lines: Vec<String> = self.paragraphs.iter().map(Paragraph::text).collect();
        lines.join("\n")
    }
}

/// Больше Office в таблице документа не принимает.
const MAX_COLUMNS: usize = 16_384;

impl Table {
    /// Раскладывает ячейки по сетке и сообщает её размер: строки и столбцы.
    pub fn grid(&self) -> (Vec<Placed<'_>>, usize, usize) {
        // Для каждого столбца — строка, до которой он занят сверху.
        let mut busy: Vec<usize> = Vec::new();
        let (mut cells, mut width) = (Vec::new(), 0);
        for (row, line) in self.rows.iter().enumerate() {
            let mut column = 0;
            for cell in line {
                while busy.get(column).is_some_and(|until| *until > row) {
                    column += 1;
                }
                let end = column.saturating_add(cell.columns.max(1) as usize);
                if end > MAX_COLUMNS {
                    break;
                }
                if busy.len() < end {
                    busy.resize(end, 0);
                }
                // Ячейка не выходит за последнюю строку таблицы.
                let rows = (cell.rows.max(1) as usize).min(self.rows.len() - row);
                busy[column..end].fill(row + rows);
                cells.push(Placed { row, column, cell });
                column = end;
                width = width.max(end);
            }
        }
        (cells, self.rows.len(), width)
    }

    /// Тексты по сетке. Места под объединёнными ячейками пусты.
    pub fn texts(&self) -> Vec<Vec<String>> {
        let (cells, rows, columns) = self.grid();
        let mut output = vec![vec![String::new(); columns]; rows];
        for placed in cells {
            output[placed.row][placed.column] = placed.cell.text();
        }
        output
    }
}

impl Excerpt {
    pub fn is_empty(&self) -> bool {
        self.blocks.iter().all(|block| match block {
            Block::Paragraph(paragraph) => paragraph.is_empty(),
            Block::Table(table) => table.rows.iter().all(Vec::is_empty),
        })
    }

    /// Есть ли здесь что-то, чего не передать простым текстом.
    pub fn is_rich(&self) -> bool {
        self.blocks.iter().any(|block| match block {
            Block::Table(_) => true,
            Block::Paragraph(paragraph) => {
                !paragraph.is_inline()
                    || paragraph.pieces.iter().any(|piece| match piece {
                        Piece::Text(_, look) => !look.is_plain(),
                        Piece::Picture(_) => true,
                    })
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cell(text: &str, columns: u32, rows: u32) -> Cell {
        let mut paragraph = Paragraph::default();
        paragraph.push(text, &Look::default());
        Cell {
            paragraphs: vec![paragraph],
            columns,
            rows,
            ..Cell::default()
        }
    }

    #[test]
    fn joined_cells_move_their_neighbours() {
        let table = Table {
            rows: vec![
                vec![cell("a", 1, 2), cell("b", 2, 1)],
                vec![cell("c", 1, 1), cell("d", 1, 9)],
            ],
        };
        let (cells, rows, columns) = table.grid();
        assert_eq!((rows, columns), (2, 3));
        let places: Vec<_> = cells.iter().map(|one| (one.row, one.column)).collect();
        assert_eq!(places, [(0, 0), (0, 1), (1, 1), (1, 2)]);
        assert_eq!(table.texts(), [["a", "b", ""], ["", "c", "d"]]);
    }

    #[test]
    fn neighbours_with_one_look_are_joined() {
        let mut paragraph = Paragraph::default();
        paragraph.push("а", &Look::default());
        paragraph.push("б", &Look::default());
        assert_eq!(paragraph.pieces.len(), 1);
        assert!(paragraph.is_inline());
    }
}
