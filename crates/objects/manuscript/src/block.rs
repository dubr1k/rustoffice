//! Абзацы и то, что стоит внутри строк.

use std::sync::Arc;

use ro_equations::Equation;

use crate::{Align, ParagraphLook, Table, TextLook};

/// Абзацев на порядки больше, чем таблиц: лишняя косвенность им дороже.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum Block {
    Paragraph(Paragraph),
    Table(Table),
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Paragraph {
    pub style: Option<String>,
    pub look: ParagraphLook,
    /// Оформление знака конца абзаца: от него зависит высота пустой строки.
    pub mark: TextLook,
    pub pieces: Vec<Piece>,
    /// Номер места в исходном файле, если формат умеет править его на месте.
    /// В DOCX не попадает.
    pub origin: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Break {
    Line,
    Page,
    Column,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    /// Текст с табуляциями. Перевод строки записывается как [`Break::Line`].
    Text(String, TextLook),
    Break(Break),
    Picture(Picture),
    /// Уравнение. Край есть у того, что стоит отдельной строкой.
    Equation(Arc<Equation>, Option<Align>),
    /// Код поля и показанный результат.
    Field(String, Vec<Piece>),
    /// Ссылка на адрес или `#закладку`.
    Link(String, Vec<Piece>),
    /// Номер в [`crate::Manuscript::notes`].
    Note(usize, TextLook),
    BookmarkStart(String),
    BookmarkEnd(String),
    /// Номер в [`crate::Manuscript::comments`].
    CommentStart(usize),
    CommentEnd(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Wrap {
    /// Текст обходит рамку рисунка.
    Around,
    /// Текст только сверху и снизу.
    Above,
    /// Рисунок поверх текста.
    Front,
    Behind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Place {
    /// В строке текста.
    #[default]
    Inline,
    /// Отступы от поля страницы и от абзаца.
    Floating { left: i32, top: i32, wrap: Wrap },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Picture {
    pub data: Arc<[u8]>,
    /// Расширение файла без точки: `png`, `jpeg`, `emf`.
    pub extension: &'static str,
    pub width: i32,
    pub height: i32,
    /// Обрезка слева, сверху, справа и снизу в тысячных долях.
    pub crop: [i32; 4],
    pub description: String,
    pub place: Place,
}

impl Picture {
    /// Вид изображения по первым байтам. `None` — такой не вставляется.
    pub fn sniff(data: &[u8]) -> Option<&'static str> {
        ro_codecs::raster::sniff(data)
    }
}

impl Paragraph {
    /// Добавляет текст и сливает его с соседним в том же оформлении.
    pub fn push(&mut self, text: &str, look: &TextLook) {
        push(&mut self.pieces, text, look);
    }

    /// Показанный текст без удалённого исправлениями.
    pub fn text(&self) -> String {
        let mut output = String::new();
        collect(&self.pieces, &mut output);
        output
    }

    pub fn is_empty(&self) -> bool {
        self.pieces.is_empty()
    }
}

/// Добавляет текст к кускам строки. Переводы строк становятся разрывами,
/// остальные управляющие знаки отбрасываются.
pub fn push(pieces: &mut Vec<Piece>, text: &str, look: &TextLook) {
    for (index, line) in text.split('\n').enumerate() {
        if index > 0 {
            pieces.push(Piece::Break(Break::Line));
        }
        let clean = |symbol: &char| *symbol == '\t' || !symbol.is_control();
        let line: String = line.chars().filter(clean).collect();
        if line.is_empty() {
            continue;
        }
        match pieces.last_mut() {
            Some(Piece::Text(last, own)) if own == look => last.push_str(&line),
            _ => pieces.push(Piece::Text(line, look.clone())),
        }
    }
}

fn collect(pieces: &[Piece], output: &mut String) {
    for piece in pieces {
        match piece {
            Piece::Text(text, look) if !look.is_deleted() => output.push_str(text),
            Piece::Break(Break::Line) => output.push('\n'),
            Piece::Equation(equation, _) => output.push_str(&equation.to_string()),
            Piece::Field(_, inner) | Piece::Link(_, inner) => collect(inner, output),
            _ => {}
        }
    }
}

/// После номера сноски Word ставит пробел. Он часть оформления, а не текста.
pub fn drop_leading_space(blocks: &mut [Block]) {
    if let Some(Block::Paragraph(paragraph)) = blocks.first_mut()
        && let Some(Piece::Text(text, _)) = paragraph.pieces.first_mut()
        && text.starts_with([' ', '\t'])
    {
        text.remove(0);
        if text.is_empty() {
            paragraph.pieces.remove(0);
        }
    }
}
