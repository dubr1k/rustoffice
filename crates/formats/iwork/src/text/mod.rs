//! Текст: одна строка со служебными знаками и таблицы, где написано, с какого
//! места какое действует оформление.

mod letters;
mod lines;
pub mod story;

use std::collections::HashMap;

pub use letters::{Caps, Letters, Script, Underline};
pub use lines::{Align, Digits, Label, Leading, Level, Paragraph, Tab, TabAlign, levels};

use crate::file::{File, Message};
use crate::ids;
use crate::style::Style;

/// Знак, на месте которого стоит рисунок, таблица или номер страницы.
const OBJECT: char = '\u{FFFC}';

/// Правка рецензента, вставка или удаление.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    pub is_insertion: bool,
    pub author: String,
    /// Секунды от начала 2001 года.
    pub moment: Option<i64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Piece {
    Text(String),
    Line,
    Page,
    Column,
    PageNumber,
    PageCount,
    /// Объект в строке: описание привязки.
    Object(u64),
    /// Текст сноски.
    Note(u64),
}

/// Кусок строки в одном оформлении.
#[derive(Debug, Clone, PartialEq)]
pub struct Run {
    pub piece: Piece,
    /// Оформление поверх стиля абзаца.
    pub letters: Letters,
    pub link: Option<String>,
    pub change: Option<Change>,
    /// Примечание, которое стоит у этого текста.
    pub comment: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct Line<'a> {
    pub style: Style<'a>,
    /// Стиль списка и уровень с нуля.
    pub list: Option<(u64, usize)>,
    pub runs: Vec<Run>,
    /// С этого абзаца начинается раздел документа.
    pub section: Option<u64>,
    /// С этого абзаца меняются колонки.
    pub columns: Option<u64>,
}

impl Line<'_> {
    pub fn text(&self) -> String {
        let mut output = String::new();
        for run in &self.runs {
            match &run.piece {
                Piece::Text(text) => output.push_str(text),
                Piece::Line => output.push('\n'),
                _ => {}
            }
        }
        output
    }
}

/// Весь текст одной строкой.
pub fn plain(lines: &[Line]) -> String {
    let lines: Vec<String> = lines.iter().map(Line::text).collect();
    lines.join("\n")
}

/// Таблица «с какого знака действует».
struct Track<T> {
    entries: Vec<(usize, T)>,
    next: usize,
}

impl<T: Copy> Track<T> {
    fn new(own: Message, field: u64, read: impl Fn(Message) -> T) -> Self {
        let table = own.message(field).unwrap_or_default();
        let entries = table.messages(1);
        let mut entries: Vec<_> = entries
            .map(|own| (own.size(1).unwrap_or(0), read(own)))
            .collect();
        entries.sort_by_key(|own| own.0);
        Self { entries, next: 0 }
    }

    /// Переходит к месту `at`. Возвращает запись, если она началась не позже и
    /// раньше не возвращалась.
    fn advance(&mut self, at: usize) -> Option<T> {
        let mut found = None;
        while let Some((start, own)) = self.entries.get(self.next) {
            if *start > at {
                break;
            }
            found = Some(*own);
            self.next += 1;
        }
        found
    }

    /// Где начинается следующая запись.
    fn border(&self) -> usize {
        self.entries.get(self.next).map_or(usize::MAX, |own| own.0)
    }
}

fn object(own: Message) -> Option<u64> {
    own.reference(2)
}

/// Чтение текста с памятью об уже разобранных стилях.
pub struct Texts<'a> {
    file: &'a File,
    paragraphs: HashMap<u64, Style<'a>>,
    letters: HashMap<u64, Letters>,
    /// Есть ли у стиля списка отметки.
    lists: HashMap<u64, bool>,
}

impl<'a> Texts<'a> {
    pub fn new(file: &'a File) -> Self {
        Self {
            file,
            paragraphs: HashMap::new(),
            letters: HashMap::new(),
            lists: HashMap::new(),
        }
    }

    pub fn paragraph(&mut self, id: Option<u64>) -> Style<'a> {
        let Some(id) = id else {
            return Style::default();
        };
        let file = self.file;
        let read = || Style::read(file, Some(id), ids::PARAGRAPH_STYLE, &[1]);
        self.paragraphs.entry(id).or_insert_with(read).clone()
    }

    fn letters(&mut self, id: Option<u64>) -> Letters {
        let Some(id) = id else {
            return Letters::default();
        };
        let file = self.file;
        let read = || Letters::of(&Style::read(file, Some(id), ids::CHARACTER_STYLE, &[1]));
        self.letters.entry(id).or_insert_with(read).clone()
    }

    fn is_list(&mut self, id: u64) -> bool {
        let file = self.file;
        let read = || !levels(file, id).is_empty();
        *self.lists.entry(id).or_insert_with(read)
    }

    fn link(&self, id: Option<u64>) -> Option<String> {
        let own = self.file.get(id, &[ids::HYPERLINK])?;
        own.text(2).filter(|address| !address.trim().is_empty())
    }

    fn change(&self, id: Option<u64>, is_insertion: bool) -> Option<Change> {
        let own = self.file.get(id, &[ids::CHANGE])?;
        let session = self.file.get(own.reference(2), &[ids::CHANGE_SESSION]);
        let session = session.unwrap_or_default();
        let date = [own, session].into_iter().find_map(|own| own.message(3));
        Some(Change {
            is_insertion,
            author: author(self.file, session.reference(2)),
            moment: date.and_then(|own| own.float(1)).map(|own| own as i64),
        })
    }

    /// Примечание по выделению, к которому оно относится.
    fn comment(&self, id: Option<u64>) -> Option<u64> {
        let own = self.file.get(id, &[ids::HIGHLIGHT])?;
        own.reference(1)
    }

    /// Что стоит на месте знака-заменителя.
    fn attached(&self, id: Option<u64>) -> Option<Piece> {
        let own = self.file.object(id?)?;
        match own.kind {
            ids::DRAWABLE_ATTACHMENT => Some(Piece::Object(own.id)),
            ids::NUMBER_ATTACHMENT => {
                let kind = own.message.message(1).and_then(|own| own.number(2));
                match kind.unwrap_or(0) {
                    0 => Some(Piece::PageNumber),
                    1 => Some(Piece::PageCount),
                    _ => None,
                }
            }
            _ => None,
        }
    }

    /// Абзацы текста. Номер может указывать на обёртку текста ячейки.
    pub fn read(&mut self, id: Option<u64>) -> Vec<Line<'a>> {
        let own = id.and_then(|id| self.file.object(id));
        match own {
            Some(own) if ids::STORAGES.contains(&own.kind) => self.storage(own.message),
            Some(own) if own.kind == ids::RICH_TEXT => {
                let inner = self.file.get(own.message.reference(1), &ids::STORAGES);
                inner.map_or_else(Vec::new, |own| self.storage(own))
            }
            _ => Vec::new(),
        }
    }

    fn storage(&mut self, own: Message<'a>) -> Vec<Line<'a>> {
        let text = own.texts(3).concat();
        let mut styles = Track::new(own, 5, object);
        let mut places = Track::new(own, 6, |own| own.size(2).unwrap_or(0));
        let mut lists = Track::new(own, 7, object);
        let mut faces = Track::new(own, 8, object);
        let mut attached = Track::new(own, 9, object);
        let mut fields = Track::new(own, 11, object);
        let mut columns = Track::new(own, 12, object);
        let mut notes = Track::new(own, 16, object);
        let mut sections = Track::new(own, 17, object);
        let mut inserted = Track::new(own, 21, object);
        let mut deleted = Track::new(own, 22, object);
        let mut marked = Track::new(own, 23, object);

        let mut output = Vec::new();
        let mut line = Line::default();
        let (mut style, mut list, mut level) = (Style::default(), None, 0);
        let (mut letters, mut link) = (Letters::default(), None);
        let (mut insertion, mut deletion, mut comment) = (None, None, None);
        // Места считаются в UTF-16, как в строках macOS.
        let mut at = 0;
        let mut is_start = true;
        let mut border = 0;
        // Последний кусок строки — текст в нынешнем оформлении.
        let mut is_same = false;
        for symbol in text.chars().chain(std::iter::once('\n')) {
            if is_start {
                if let Some(id) = styles.advance(at) {
                    style = self.paragraph(id);
                }
                if let Some(id) = lists.advance(at) {
                    list = id.filter(|id| self.is_list(*id));
                }
                level = places.advance(at).unwrap_or(level);
                line.style = style.clone();
                line.list = list.map(|id| (id, level.min(lines::LEVELS - 1)));
                line.section = sections.advance(at).flatten();
                line.columns = columns.advance(at).flatten();
                (is_start, is_same) = (false, false);
            }
            if at >= border {
                is_same = false;
                if let Some(id) = faces.advance(at) {
                    letters = self.letters(id);
                }
                if let Some(id) = fields.advance(at) {
                    link = self.link(id);
                }
                if let Some(id) = inserted.advance(at) {
                    insertion = self.change(id, true);
                }
                if let Some(id) = deleted.advance(at) {
                    deletion = self.change(id, false);
                }
                if let Some(id) = marked.advance(at) {
                    comment = self.comment(id);
                }
                let tracks = [&faces, &fields, &inserted, &deleted, &marked];
                border = tracks.map(Track::border).into_iter().min().unwrap_or(0);
            }
            let object = attached.advance(at);
            let note = notes.advance(at);
            if is_same && !symbol.is_control() && !matches!(symbol, OBJECT | '\u{2028}') {
                if let Some(Run {
                    piece: Piece::Text(text),
                    ..
                }) = line.runs.last_mut()
                {
                    text.push(symbol);
                }
                at += symbol.len_utf16();
                continue;
            }
            let (piece, is_end) = match symbol {
                '\n' => (None, true),
                // Разделы видны по своей таблице, а знак только заканчивает
                // абзац.
                '\u{4}' => (None, true),
                '\u{5}' => (Some(Piece::Page), true),
                '\u{C}' => (Some(Piece::Column), true),
                '\r' | '\u{B}' | '\u{2028}' => (Some(Piece::Line), false),
                '\u{E}' => (note.flatten().map(Piece::Note), false),
                OBJECT => (self.attached(object.flatten()), false),
                '\t' => (Some(Piece::Text("\t".to_owned())), false),
                other if other.is_control() => (None, false),
                other => (Some(Piece::Text(other.to_string())), false),
            };
            if let Some(piece) = piece {
                is_same = matches!(piece, Piece::Text(_));
                let run = Run {
                    piece,
                    letters: letters.clone(),
                    link: link.clone(),
                    change: deletion.clone().or_else(|| insertion.clone()),
                    comment,
                };
                push(&mut line.runs, run);
            }
            at += symbol.len_utf16();
            if is_end {
                output.push(std::mem::take(&mut line));
                is_start = true;
            }
        }
        output
    }
}

/// Соседний текст с одинаковым оформлением сливается.
fn push(runs: &mut Vec<Run>, run: Run) {
    if let (Some(last), Piece::Text(text)) = (runs.last_mut(), &run.piece)
        && let Piece::Text(before) = &mut last.piece
        && last.letters == run.letters
        && last.link == run.link
        && last.change == run.change
        && last.comment == run.comment
    {
        before.push_str(text);
        return;
    }
    runs.push(run);
}

/// Имя автора примечания или правки.
pub fn author(file: &File, id: Option<u64>) -> String {
    let own = file.get(id, &[ids::AUTHOR]);
    own.and_then(|own| own.text(1)).unwrap_or_default()
}
