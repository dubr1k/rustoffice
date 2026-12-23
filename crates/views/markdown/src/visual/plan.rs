//! Что показать вместо знаков разметки: участки текста, пункты списков и
//! блоки, которые рисуются целиком. Строится из дерева предпросмотра.

use std::ops::Range;
use std::sync::Arc;

use ro_equations::Equation;
use ro_i18n::Language;
use ro_markdown::{Block, BlockKind, Inline, InlineStyle};

use crate::row::Label;
use crate::tree::is_diagram;

/// Отступ цитаты и пункта списка без масштаба.
const QUOTE: f32 = 18.0;
const ITEM: f32 = 24.0;

/// Видимый участок текста.
pub(super) struct Span {
    pub range: Range<usize>,
    pub style: InlineStyle,
    pub target: Option<String>,
    /// Текст, который отличается от исходника: сущность, сноска, рисунок.
    pub stand_in: Option<String>,
    pub equation: Option<Equation>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum LeafKind {
    /// Уровень заголовка, у обычного текста 0.
    Text(u8),
    /// Термин списка определений.
    Term,
    Code,
    /// HTML и метаданные показываются как есть.
    Raw,
    Rule,
}

/// Строки одного абзаца, заголовка или блока кода.
pub(super) struct Leaf {
    pub lines: Range<usize>,
    pub kind: LeafKind,
    pub inset: f32,
    pub bars: Vec<f32>,
}

pub(super) struct Item {
    /// Место знака пункта в исходнике.
    pub at: usize,
    pub inset: f32,
    pub label: Label,
}

/// Таблица, рисунок, диаграмма или формула отдельной строкой.
pub(crate) struct Piece {
    pub lines: Range<usize>,
    pub block: Block,
    pub inset: f32,
}

#[derive(Default)]
pub(super) struct Plan {
    pub spans: Vec<Span>,
    pub leaves: Vec<Leaf>,
    pub items: Vec<Item>,
    pub pieces: Vec<Arc<Piece>>,
}

/// Где лежит блок.
#[derive(Clone, Default)]
struct Place {
    inset: f32,
    bars: Vec<f32>,
}

/// Строки, которые занимает диапазон, без последнего перевода строки.
fn lines(text: &str, range: &Range<usize>) -> Range<usize> {
    let start = text[..range.start].rfind('\n').map_or(0, |at| at + 1);
    let end = range.start + text[range.clone()].trim_end().len();
    let rest = text[end..].find('\n').map_or(text.len(), |at| end + at);
    start..rest
}

impl Plan {
    pub fn new(text: &str, blocks: &[Block], language: Language) -> Self {
        let mut plan = Self::default();
        plan.walk(text, blocks, &Place::default(), language);
        plan.spans.sort_by_key(|span| span.range.start);
        plan
    }

    /// Участки, которые пересекают строку.
    pub fn spans_in(&self, line: &Range<usize>) -> impl Iterator<Item = &Span> {
        let first = self
            .spans
            .partition_point(|span| span.range.end <= line.start);
        let (end, all) = (line.end, self.spans[first..].iter());
        all.take_while(move |span| span.range.start < end)
    }

    pub fn leaf_at(&self, start: usize) -> Option<&Leaf> {
        let after = self
            .leaves
            .partition_point(|leaf| leaf.lines.start <= start);
        // Вложенный блок может кончаться раньше внешнего.
        let mut near = self.leaves[..after].iter().rev().take(4);
        near.find(|leaf| leaf.lines.end >= start)
    }

    pub fn piece_at(&self, start: usize) -> Option<&Arc<Piece>> {
        let after = self
            .pieces
            .partition_point(|piece| piece.lines.start <= start);
        let near = self.pieces[..after].last()?;
        (near.lines.end >= start).then_some(near)
    }

    pub fn items_in(&self, line: &Range<usize>) -> impl Iterator<Item = &Item> {
        let first = self.items.partition_point(|item| item.at < line.start);
        let (end, all) = (line.end, self.items[first..].iter());
        all.take_while(move |item| item.at <= end)
    }

    fn walk(&mut self, text: &str, blocks: &[Block], place: &Place, language: Language) {
        for block in blocks {
            self.block(text, block, place, language);
        }
    }

    fn leaf(&mut self, text: &str, range: &Range<usize>, kind: LeafKind, place: &Place) {
        self.leaves.push(Leaf {
            lines: lines(text, range),
            kind,
            inset: place.inset,
            bars: place.bars.clone(),
        });
    }

    /// Собственный текст блока.
    fn text(
        &mut self,
        text: &str,
        block: &Block,
        kind: LeafKind,
        place: &Place,
        language: Language,
    ) {
        let (Some(first), Some(last)) = (block.inlines.first(), block.inlines.last()) else {
            return;
        };
        // У пункта списка дальше идут вложенные блоки, у заголовка — черта.
        let range = match block.kind {
            BlockKind::Item(_) => first.range.start..last.range.end,
            _ => block.range.clone(),
        };
        self.leaf(text, &range, kind, place);
        for inline in &block.inlines {
            self.spans.extend(span(text, inline, language));
        }
    }

    fn block(&mut self, text: &str, block: &Block, place: &Place, language: Language) {
        let inner = |inset: f32| Place {
            inset: place.inset + inset,
            bars: place.bars.clone(),
        };
        match &block.kind {
            BlockKind::Heading(level) => {
                self.text(text, block, LeafKind::Text(*level), place, language);
            }
            BlockKind::Paragraph if is_piece(block) => self.piece(text, block, place),
            BlockKind::Table(_) => self.piece(text, block, place),
            BlockKind::Paragraph
            | BlockKind::Math
            | BlockKind::Cell
            | BlockKind::Row { .. }
            | BlockKind::Item(_) => {
                self.text(text, block, LeafKind::Text(0), place, language);
                self.walk(text, &block.children, place, language);
            }
            BlockKind::Quote => {
                let mut inner = inner(QUOTE);
                inner.bars.push(place.inset);
                self.walk(text, &block.children, &inner, language);
            }
            BlockKind::List(first) => {
                let mut number = first.unwrap_or(0);
                for child in &block.children {
                    let BlockKind::Item(task) = &child.kind else {
                        self.block(text, child, place, language);
                        continue;
                    };
                    let label = match (task, first) {
                        (Some((done, marker)), _) => Label::Task(*done, marker.clone()),
                        (None, Some(_)) => Label::Text(format!("{number}.")),
                        (None, None) => Label::Bullet,
                    };
                    number = number.saturating_add(1);
                    let inner = inner(ITEM);
                    self.items.push(Item {
                        at: child.range.start,
                        inset: inner.inset,
                        label,
                    });
                    self.block(text, child, &inner, language);
                }
            }
            BlockKind::Code(language) if is_diagram(language) => self.piece(text, block, place),
            BlockKind::Code(_) => self.leaf(text, &block.range, LeafKind::Code, place),
            BlockKind::Html | BlockKind::Metadata => {
                self.leaf(text, &block.range, LeafKind::Raw, place);
            }
            BlockKind::Rule => self.leaf(text, &block.range, LeafKind::Rule, place),
            BlockKind::Footnote(name) => {
                let label = format!("[{name}]");
                let inner = inner(ITEM.max(label.chars().count() as f32 * 9.0));
                self.items.push(Item {
                    at: block.range.start,
                    inset: inner.inset,
                    label: Label::Text(label),
                });
                self.text(text, block, LeafKind::Text(0), &inner, language);
                self.walk(text, &block.children, &inner, language);
            }
            BlockKind::Definition { title } => {
                let (kind, inner) = match title {
                    true => (LeafKind::Term, inner(0.0)),
                    false => (LeafKind::Text(0), inner(ITEM)),
                };
                self.text(text, block, kind, &inner, language);
                self.walk(text, &block.children, &inner, language);
            }
        }
    }

    fn piece(&mut self, text: &str, block: &Block, place: &Place) {
        self.pieces.push(Arc::new(Piece {
            lines: lines(text, &block.range),
            block: block.clone(),
            inset: place.inset,
        }));
    }
}

/// Абзац из одних рисунков или формул отдельной строкой.
fn is_piece(block: &Block) -> bool {
    let is_blank = |inline: &Inline| !inline.is_image && inline.text.trim().is_empty();
    let mut solid = block
        .inlines
        .iter()
        .filter(|inline| !is_blank(inline))
        .peekable();
    let is_drawn =
        |inline: &Inline| inline.is_image || inline.style.display && inline.equation.is_some();
    solid.peek().is_some() && solid.all(is_drawn)
}

/// Видимая часть отрывка. Переводы строк своего участка не имеют.
fn span(text: &str, inline: &Inline, language: Language) -> Option<Span> {
    let source = text.get(inline.range.clone())?;
    let is_break = inline.text.trim().is_empty() && source.contains('\n');
    if is_break || source.is_empty() {
        return None;
    }
    let mut output = Span {
        range: inline.range.clone(),
        style: inline.style,
        target: inline.target.clone(),
        stand_in: None,
        equation: inline.equation.clone(),
    };
    if inline.is_image {
        let name = match inline.text.trim() {
            "" => language.pick("рисунок", "picture"),
            name => name,
        };
        output.stand_in = Some(format!("[{name}]"));
    } else if inline.style.code || inline.style.math && inline.equation.is_none() {
        // Кавычки кода и знаки доллара прячутся, содержимое остаётся.
        let mark = if inline.style.code { '`' } else { '$' };
        let size = source.len() - source.trim_start_matches(mark).len();
        if source.len() > 2 * size {
            output.range = inline.range.start + size..inline.range.end - size;
        }
    } else if inline.equation.is_none() && source != inline.text && !source.contains('\n') {
        output.stand_in = Some(inline.text.clone());
    }
    Some(output)
}
