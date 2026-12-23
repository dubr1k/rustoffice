//! Готовые абзацы и строка, которая сейчас набирается.

use ro_manuscript::{Block, Break, Paragraph, Piece, TextLook};

/// Отметка пункта, которая ждёт его текста.
#[derive(Debug, Clone, Default)]
pub(crate) struct Item {
    /// Список документа и уровень. `None` — отметка записана текстом.
    pub list: Option<(usize, u8)>,
    pub label: Vec<Piece>,
    pub hang: i32,
}

/// Часть рисунка или колонка своей ширины.
#[derive(Debug)]
pub(crate) struct Panel {
    pub width: i32,
    pub blocks: Vec<Block>,
}

#[derive(Default)]
pub(crate) struct Line {
    pub paragraph: Paragraph,
    text: String,
    look: TextLook,
}

/// Одна последовательность абзацев: документ, ячейка, сноска или заголовок.
#[derive(Default)]
pub(crate) struct Flow {
    pub blocks: Vec<Block>,
    pub line: Option<Line>,
    /// Часть строки: абзацев в ней нет.
    pub is_inline: bool,
    /// Промежуток перед следующим абзацем.
    pub before: i32,
    pub has_page_break: bool,
    /// Следующий абзац продолжает прерванный: отступа первой строки нет.
    pub is_tight: bool,
    pub is_after_heading: bool,
    pub item: Option<Item>,
    /// Закладки, для которых ещё нет абзаца.
    pub marks: Vec<Piece>,
    /// Части, которые встанут рядом друг с другом.
    pub panels: Vec<Panel>,
}

impl Flow {
    pub fn inline() -> Self {
        Self {
            is_inline: true,
            line: Some(Line::default()),
            ..Self::default()
        }
    }

    pub fn text(&mut self, text: &str, look: &TextLook) {
        let line = self.line.get_or_insert_default();
        if line.look != *look {
            line.flush();
            line.look = look.clone();
        }
        line.text.push_str(text);
    }

    pub fn space(&mut self, look: &TextLook) {
        if self.line.as_ref().is_some_and(Line::takes_space) {
            self.text(" ", look);
        }
    }

    /// Убирает пробел в конце набранного.
    pub fn unspace(&mut self) {
        if let Some(line) = &mut self.line {
            line.flush();
            if let Some(Piece::Text(text, _)) = line.paragraph.pieces.last_mut() {
                text.truncate(text.trim_end_matches(' ').len());
                if text.is_empty() {
                    line.paragraph.pieces.pop();
                }
            }
        }
    }

    pub fn piece(&mut self, piece: Piece) {
        let line = self.line.get_or_insert_default();
        line.flush();
        line.paragraph.pieces.push(piece);
    }

    /// Набрано ли что-нибудь, кроме закладок.
    pub fn has_text(&self) -> bool {
        self.line.as_ref().is_some_and(|line| {
            let mut pieces = line.paragraph.pieces.iter();
            !line.text.is_empty() || pieces.any(is_visible)
        })
    }

    /// Заканчивает абзац. Пустой в документ не попадает.
    pub fn close(&mut self) {
        if self.is_inline {
            return;
        }
        let Some(mut line) = self.line.take() else {
            return;
        };
        line.flush();
        tidy(&mut line.paragraph.pieces);
        if !line.paragraph.pieces.iter().any(is_visible) {
            self.marks.append(&mut line.paragraph.pieces);
            return;
        }
        self.blocks.push(Block::Paragraph(line.paragraph));
    }

    /// Куски строки, которая собиралась отдельно.
    pub fn into_pieces(self) -> Vec<Piece> {
        let mut line = self.line.unwrap_or_default();
        line.flush();
        let mut pieces = line.paragraph.pieces;
        tidy(&mut pieces);
        pieces
    }

    pub fn last_paragraph(&mut self) -> Option<&mut Paragraph> {
        match self.blocks.last_mut() {
            Some(Block::Paragraph(paragraph)) => Some(paragraph),
            _ => None,
        }
    }
}

impl Line {
    pub fn of(paragraph: Paragraph) -> Self {
        Self {
            paragraph,
            ..Self::default()
        }
    }

    fn flush(&mut self) {
        if !self.text.is_empty() {
            let text = std::mem::take(&mut self.text);
            self.paragraph.push(&text, &self.look);
        }
    }

    /// Пробел после пробела и в начале строки ничего не меняет.
    fn takes_space(&self) -> bool {
        if !self.text.is_empty() {
            return !self.text.ends_with([' ', '\t']);
        }
        let visible = |piece: &&Piece| is_visible(piece);
        match self.paragraph.pieces.iter().rev().find(visible) {
            None | Some(Piece::Break(_)) => false,
            Some(Piece::Text(text, _)) => !text.ends_with([' ', '\t']),
            Some(_) => true,
        }
    }
}

fn is_visible(piece: &Piece) -> bool {
    !matches!(piece, Piece::BookmarkStart(_) | Piece::BookmarkEnd(_))
}

/// Пробелы и переносы в конце абзаца не печатаются.
fn tidy(pieces: &mut Vec<Piece>) {
    while let Some(at) = pieces.iter().rposition(is_visible) {
        match &mut pieces[at] {
            Piece::Break(Break::Line) => {
                pieces.remove(at);
            }
            Piece::Text(text, _) => {
                text.truncate(text.trim_end_matches(' ').len());
                if !text.is_empty() {
                    break;
                }
                pieces.remove(at);
            }
            _ => break,
        }
    }
}
