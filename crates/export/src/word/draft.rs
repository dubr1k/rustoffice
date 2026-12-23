//! Черновик документа: операции, которые соберут его в пустом файле.

use ro_i18n::Language;
use ro_markdown::{Block, BlockKind};
use ro_pdf::Picture;
use ro_writer::{
    Alignment, Document, Fragment, ListMark, Operation, Paragraph, ParagraphFormat, ParagraphId,
};

use super::lists::Lists;
use super::looks::Looks;
use super::text::Piece;
use crate::Source;
use crate::beside::Beside;
use crate::footnotes::{self, Footnote};
use crate::tags::{Tag, tag};

/// Отступ уровня списка в двадцатых долях пункта, как в списках Word.
const STEP: i32 = 720;
/// Отступ цитаты.
const QUOTE: i32 = 480;
/// Глубже отступ оставил бы от строки один столбец букв.
const MAX_INDENT: i32 = 5760;

/// То, что ставится в готовый текст.
pub(super) enum Later {
    Note(String),
    Picture(Picture, String),
}

/// Собранные правки пустого документа.
pub(super) struct Built {
    pub operations: Vec<Operation>,
    pub later: Vec<(ParagraphId, usize, Later)>,
    pub has_losses: bool,
}

pub(super) struct Draft<'a> {
    pub base: &'a Document,
    pub notes: Vec<Footnote<'a>>,
    pub pictures: Beside<'a>,
    pub looks: Looks,
    lists: Lists,
    pub operations: Vec<Operation>,
    pub later: Vec<(ParagraphId, usize, Later)>,
    pub has_losses: bool,
    /// Номер следующего абзаца и его место.
    pub next: u32,
    pub at: usize,
    pub tables: usize,
    /// Последней стоит таблица: за ней нужен абзац.
    pub is_after_table: bool,
    quotes: i32,
    /// Уровни открытых списков.
    level: Option<u8>,
    /// Маркер, который достанется первому абзацу пункта.
    mark: Option<ListMark>,
    is_tight: bool,
    /// Отступ определения под термином.
    aside: i32,
}

impl<'a> Draft<'a> {
    pub fn new(
        source: &'a Source,
        base: &'a Document,
        blocks: &'a [Block],
        language: Language,
    ) -> Self {
        let last = base.paragraphs().iter().map(|paragraph| paragraph.id.0);
        Self {
            base,
            notes: footnotes::collect(blocks),
            pictures: Beside::new(source),
            looks: Looks::new(base, language),
            lists: Lists::new(base),
            operations: Vec::new(),
            later: Vec::new(),
            has_losses: false,
            next: last.max().map_or(0, |last| last.saturating_add(1)),
            // Пустой абзац документа остаётся впереди, пока не готов весь текст.
            at: base.paragraphs().len(),
            tables: 0,
            is_after_table: false,
            quotes: 0,
            level: None,
            mark: None,
            is_tight: false,
            aside: 0,
        }
    }

    pub fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            self.block(block);
        }
    }

    fn block(&mut self, block: &Block) {
        match &block.kind {
            BlockKind::Heading(level) => {
                let style = self.looks.heading(*level);
                self.lines(block, style);
            }
            BlockKind::Quote => {
                self.quotes += 1;
                self.content(block);
                self.quotes -= 1;
            }
            BlockKind::List(first) => self.list(block, *first),
            BlockKind::Item(_) => self.content(block),
            BlockKind::Code(_) | BlockKind::Metadata => self.code(&block.text()),
            BlockKind::Html => {
                let text = block.text();
                if tag(&text) != Tag::Comment {
                    self.code(&text);
                }
            }
            BlockKind::Table(alignments) => {
                self.release_mark();
                self.table(block, alignments);
            }
            BlockKind::Rule => {
                let line = Fragment::plain("* * *", Default::default());
                let format = ParagraphFormat {
                    alignment: Some(Alignment::Center),
                    ..self.format()
                };
                self.add(Piece::from(line), None, format);
            }
            // Текст сносок стоит у своих знаков.
            BlockKind::Footnote(_) => {}
            BlockKind::Definition { title: true } => {
                let style = self.quote_style();
                let format = ParagraphFormat {
                    keep_with_next: Some(true),
                    ..self.format()
                };
                let piece = self.piece(&block.inlines);
                self.add(piece.bold(), style, format);
                self.blocks(&block.children);
            }
            BlockKind::Definition { title: false } => {
                self.aside += STEP;
                self.content(block);
                self.aside -= STEP;
            }
            BlockKind::Paragraph | BlockKind::Math | BlockKind::Cell | BlockKind::Row { .. } => {
                self.content(block)
            }
        }
    }

    fn content(&mut self, block: &Block) {
        if !block.inlines.is_empty() {
            let style = self.quote_style();
            self.lines(block, style);
        }
        self.blocks(&block.children);
    }

    fn quote_style(&mut self) -> Option<String> {
        (self.quotes > 0).then(|| self.looks.quote(&mut self.operations))
    }

    /// Собственный текст блока. Формула между `$$` получает свою строку.
    fn lines(&mut self, block: &Block, style: Option<String>) {
        let inlines = &block.inlines;
        for part in inlines.chunk_by(|a, b| !a.style.display && !b.style.display) {
            let mut piece = self.piece(part);
            if piece.is_blank() && part.len() < inlines.len() {
                continue;
            }
            piece.trim();
            let format = self.format();
            self.add(piece, style.clone(), format);
        }
    }

    fn code(&mut self, text: &str) {
        let style = self.looks.code(&mut self.operations);
        let text = text.trim_end_matches('\n');
        let format = self.format();
        let piece = Piece::from(Fragment::plain(text, Default::default()));
        self.add(piece, Some(style), format);
    }

    fn list(&mut self, block: &Block, first: Option<u64>) {
        let mut items = block.children.iter();
        if !items.any(|item| matches!(item.kind, BlockKind::Item(_))) {
            return self.content(block);
        }
        // Вложенный список в начале пункта: маркер пункта стоит над ним.
        self.release_mark();
        let outer = (self.level, self.is_tight);
        let level = outer.0.map_or(0, |level| (level + 1).min(8));
        self.level = Some(level);
        let list = self.lists.open(first, level, &mut self.operations);
        for item in &block.children {
            self.is_tight = !item.inlines.is_empty();
            self.mark = Some(ListMark {
                list: list.clone(),
                level,
                label: String::new(),
                number: 0,
            });
            match &item.kind {
                BlockKind::Item(Some((is_done, _))) => self.task(item, *is_done),
                _ => self.block(item),
            }
            // Пустой пункт тоже виден.
            self.release_mark();
        }
        (self.level, self.is_tight) = outer;
    }

    /// Отметка задачи стоит в начале текста пункта.
    fn task(&mut self, item: &Block, is_done: bool) {
        let sign = if is_done { "☑ " } else { "☐ " };
        let mut item = item.clone();
        let mut place = &mut item;
        if place.inlines.is_empty()
            && let Some(at) = place
                .children
                .iter()
                .position(|child| child.kind == BlockKind::Paragraph && !child.inlines.is_empty())
        {
            place = &mut place.children[at];
        }
        if let Some(first) = place.inlines.first_mut() {
            let mut own = first.clone();
            (own.text, own.style) = (sign.to_owned(), Default::default());
            (own.is_image, own.equation, own.target, own.link) = (false, None, None, None);
            place.inlines.insert(0, own);
        }
        self.block(&item);
    }

    pub fn release_mark(&mut self) {
        if self.mark.is_some() {
            let format = self.format();
            self.add(Piece::default(), None, format);
        }
    }

    /// Отступы и промежутки по месту в списках и цитатах.
    fn format(&self) -> ParagraphFormat {
        let beside = self.quotes * QUOTE + self.aside;
        let own = self.level.map_or(0, |level| STEP * (i32::from(level) + 1));
        let is_marked = self.mark.is_some();
        // Пункт без цитаты берёт отступ у самого списка.
        let is_shifted = beside > 0 || own > 0 && !is_marked;
        ParagraphFormat {
            indent_start: is_shifted.then(|| (beside + own).min(MAX_INDENT)),
            indent_first: (is_shifted && is_marked).then_some(-360),
            space_after: (self.is_tight && self.level.is_some()).then_some(60),
            ..ParagraphFormat::default()
        }
    }

    /// Добавляет абзац в конец.
    pub fn add(&mut self, piece: Piece, style: Option<String>, format: ParagraphFormat) {
        let id = self.id();
        for (offset, later) in piece.later {
            self.later.push((id, offset, later));
        }
        let paragraph = Paragraph {
            style,
            format,
            list: self.mark.take(),
            content: piece.text,
            ..Paragraph::new(id, "")
        };
        self.operations.push(Operation::Insert {
            index: self.at,
            paragraph: Box::new(paragraph),
        });
        self.at += 1;
        self.is_after_table = false;
    }

    pub fn id(&mut self) -> ParagraphId {
        let id = ParagraphId(self.next);
        self.next = self.next.saturating_add(1);
        id
    }

    pub fn finish(mut self) -> Built {
        self.leftovers();
        if self.is_after_table {
            self.add(Piece::default(), None, ParagraphFormat::default());
        }
        // Пустой абзац нового документа больше не нужен.
        if self.at > self.base.paragraphs().len() {
            let blank = self.base.paragraphs().iter();
            self.operations
                .extend(blank.map(|paragraph| Operation::Remove {
                    paragraph: paragraph.id,
                }));
        }
        Built {
            operations: self.operations,
            later: self.later,
            has_losses: self.has_losses,
        }
    }

    /// Сноски без знака в тексте не пропадают, а встают в конец.
    fn leftovers(&mut self) {
        let left: Vec<_> = self
            .notes
            .iter()
            .filter(|note| note.marks == 0)
            .map(|note| (note.label, note.block))
            .collect();
        for (label, block) in left {
            let text = Fragment::plain(&format!("[{label}]"), Default::default());
            self.add(Piece::from(text), None, ParagraphFormat::default());
            self.content(block);
        }
    }
}
