use std::ops::Range;

use pulldown_cmark::{Alignment, CodeBlockKind, Event, LinkType, Options, Parser, Tag, TagEnd};
use ro_equations::Equation;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CellAlignment {
    #[default]
    None,
    Left,
    Center,
    Right,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Heading(u8),
    Paragraph,
    Quote,
    /// Номер первого пункта для нумерованного списка.
    List(Option<u64>),
    /// Состояние задачи, если пункт — задача, и диапазон её отметки.
    Item(Option<(bool, Range<usize>)>),
    Code(String),
    Table(Vec<CellAlignment>),
    Row {
        header: bool,
    },
    Cell,
    Rule,
    /// Сырой HTML показывается текстом и не исполняется.
    Html,
    Math,
    Footnote(String),
    Metadata,
    /// Список определений и его части.
    Definition {
        title: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct InlineStyle {
    pub bold: bool,
    pub italic: bool,
    pub strike: bool,
    pub underline: bool,
    pub code: bool,
    pub math: bool,
    /// Формула записана отдельной строкой, между `$$`.
    pub display: bool,
    pub html: bool,
    /// Знак сноски, в тексте её метка в скобках.
    pub note: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Inline {
    pub text: String,
    pub style: InlineStyle,
    /// Разобранная формула. Если запись не поддержана, остаётся только текст.
    pub equation: Option<Equation>,
    /// Адрес ссылки или изображения. Программа не открывает его сама.
    pub target: Option<String>,
    pub is_image: bool,
    /// Ссылка, в которую вложено изображение.
    pub link: Option<String>,
    pub range: Range<usize>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub kind: BlockKind,
    pub inlines: Vec<Inline>,
    pub children: Vec<Block>,
    /// Диапазон блока в исходнике.
    pub range: Range<usize>,
}

impl Block {
    pub fn text(&self) -> String {
        self.inlines
            .iter()
            .map(|inline| inline.text.as_str())
            .collect()
    }
}

/// Расширения профиля: GFM, сноски, метаданные YAML, формулы, определения и
/// ссылки между заметками.
pub(crate) fn options() -> Options {
    Options::ENABLE_TABLES
        | Options::ENABLE_STRIKETHROUGH
        | Options::ENABLE_TASKLISTS
        | Options::ENABLE_FOOTNOTES
        | Options::ENABLE_YAML_STYLE_METADATA_BLOCKS
        | Options::ENABLE_MATH
        | Options::ENABLE_DEFINITION_LIST
        | Options::ENABLE_GFM
        | Options::ENABLE_WIKILINKS
}

/// Вложенность, глубже которой блоки не создаются: их содержимое достаётся
/// последнему открытому. Дерево обходится рекурсивно, и файл из одних знаков
/// `>` иначе переполнил бы стек.
const MAX_DEPTH: usize = 64;

#[derive(Default)]
struct Builder {
    root: Vec<Block>,
    stack: Vec<Block>,
    /// Открытые блоки сверх предела.
    skipped: usize,
    style: InlineStyle,
    depth: [u32; 3],
    links: Vec<String>,
    images: Vec<Image>,
}

/// Открытое изображение. Его содержимое — подпись без оформления.
struct Image {
    target: String,
    text: String,
    range: Range<usize>,
}

/// Строит дерево предпросмотра. Диапазоны указывают на байты исходника.
pub fn preview(text: &str) -> Vec<Block> {
    let mut builder = Builder::default();
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        builder.event(event, range);
    }
    while !builder.stack.is_empty() {
        builder.close();
    }
    builder.root
}

impl Builder {
    fn event(&mut self, event: Event<'_>, range: Range<usize>) {
        if let Some(image) = self.images.last_mut() {
            match &event {
                Event::Text(text) | Event::Code(text) | Event::InlineMath(text) => {
                    return image.text.push_str(text);
                }
                Event::SoftBreak | Event::HardBreak => return image.text.push(' '),
                Event::Start(_) | Event::End(_) => {}
                _ => return,
            }
        }
        match event {
            Event::Start(tag) => self.start(tag, range),
            Event::End(tag) => self.end(tag),
            Event::Text(text) => self.inline(&text, range, |_| {}),
            Event::Code(text) => self.inline(&text, range, |style| style.code = true),
            Event::InlineMath(text) => {
                self.inline(&text, range, |style| style.math = true);
            }
            Event::DisplayMath(text) => {
                self.inline(&text, range, |style| {
                    (style.math, style.display) = (true, true);
                });
            }
            Event::Html(text) | Event::InlineHtml(text) => {
                self.inline(&text, range, |style| style.html = true);
            }
            Event::FootnoteReference(label) => {
                self.inline(&format!("[{label}]"), range, |style| style.note = true);
            }
            Event::SoftBreak => self.inline(" ", range, |_| {}),
            Event::HardBreak => self.inline("\n", range, |_| {}),
            Event::Rule => {
                self.open(BlockKind::Rule, range);
                self.close();
            }
            Event::TaskListMarker(done) => {
                let item = self
                    .stack
                    .iter_mut()
                    .rev()
                    .find(|block| matches!(block.kind, BlockKind::Item(_)));
                if let Some(block) = item {
                    block.kind = BlockKind::Item(Some((done, range)));
                }
            }
        }
    }

    fn open(&mut self, kind: BlockKind, range: Range<usize>) {
        if self.stack.len() >= MAX_DEPTH {
            self.skipped += 1;
            return;
        }
        self.stack.push(Block {
            kind,
            inlines: Vec::new(),
            children: Vec::new(),
            range,
        });
    }

    fn close(&mut self) {
        if self.skipped > 0 {
            self.skipped -= 1;
            return;
        }
        if let Some(mut block) = self.stack.pop() {
            underline(&mut block.inlines);
            match self.stack.last_mut() {
                Some(parent) => parent.children.push(block),
                None => self.root.push(block),
            }
        }
    }

    fn inline(&mut self, text: &str, range: Range<usize>, change: impl Fn(&mut InlineStyle)) {
        let mut style = self.style;
        change(&mut style);
        self.push(Inline {
            text: text.to_owned(),
            style,
            equation: style.math.then(|| Equation::parse(text).ok()).flatten(),
            target: self.links.last().cloned(),
            is_image: false,
            link: None,
            range,
        });
    }

    /// Подпись вложенного изображения достаётся внешнему.
    fn image(&mut self) {
        let Some(image) = self.images.pop() else {
            return;
        };
        if let Some(outer) = self.images.last_mut() {
            return outer.text.push_str(&image.text);
        }
        self.push(Inline {
            text: image.text,
            style: self.style,
            equation: None,
            target: Some(image.target),
            is_image: true,
            link: self.links.last().cloned(),
            range: image.range,
        });
    }

    fn push(&mut self, inline: Inline) {
        match self.stack.last_mut() {
            Some(block) => block.inlines.push(inline),
            None => {
                self.open(BlockKind::Paragraph, inline.range.clone());
                if let Some(block) = self.stack.last_mut() {
                    block.inlines.push(inline);
                }
                self.close();
            }
        }
    }

    fn start(&mut self, tag: Tag<'_>, range: Range<usize>) {
        let kind = match tag {
            Tag::Paragraph => BlockKind::Paragraph,
            Tag::Heading { level, .. } => BlockKind::Heading(level as u8),
            Tag::BlockQuote(_) => BlockKind::Quote,
            Tag::CodeBlock(CodeBlockKind::Fenced(language)) => {
                BlockKind::Code(language.into_string())
            }
            Tag::CodeBlock(CodeBlockKind::Indented) => BlockKind::Code(String::new()),
            Tag::List(first) => BlockKind::List(first),
            Tag::Item => BlockKind::Item(None),
            Tag::Table(alignments) => BlockKind::Table(
                alignments
                    .into_iter()
                    .map(|alignment| match alignment {
                        Alignment::None => CellAlignment::None,
                        Alignment::Left => CellAlignment::Left,
                        Alignment::Center => CellAlignment::Center,
                        Alignment::Right => CellAlignment::Right,
                    })
                    .collect(),
            ),
            Tag::TableHead => BlockKind::Row { header: true },
            Tag::TableRow => BlockKind::Row { header: false },
            Tag::TableCell => BlockKind::Cell,
            Tag::HtmlBlock => BlockKind::Html,
            Tag::FootnoteDefinition(label) => BlockKind::Footnote(label.into_string()),
            Tag::MetadataBlock(_) => BlockKind::Metadata,
            Tag::DefinitionList => BlockKind::List(None),
            Tag::DefinitionListTitle => BlockKind::Definition { title: true },
            Tag::DefinitionListDefinition => BlockKind::Definition { title: false },
            Tag::Emphasis => return self.emphasis(0, 1),
            Tag::Strong => return self.emphasis(1, 1),
            Tag::Strikethrough => return self.emphasis(2, 1),
            Tag::Link {
                link_type: LinkType::WikiLink { .. },
                dest_url,
                ..
            } => {
                // Скобки отличают имя заметки от пути к файлу.
                return self.links.push(format!("[[{dest_url}]]"));
            }
            Tag::Link { dest_url, .. } => {
                return self.links.push(dest_url.into_string());
            }
            Tag::Image { dest_url, .. } => {
                return self.images.push(Image {
                    target: dest_url.into_string(),
                    text: String::new(),
                    range,
                });
            }
            _ => return,
        };
        self.open(kind, range);
    }

    fn end(&mut self, tag: TagEnd) {
        match tag {
            TagEnd::Emphasis => self.emphasis(0, -1),
            TagEnd::Strong => self.emphasis(1, -1),
            TagEnd::Strikethrough => self.emphasis(2, -1),
            TagEnd::Link => {
                self.links.pop();
            }
            TagEnd::Image => self.image(),
            TagEnd::Superscript | TagEnd::Subscript => {}
            _ => self.close(),
        }
    }

    fn emphasis(&mut self, slot: usize, change: i32) {
        self.depth[slot] = self.depth[slot].saturating_add_signed(change);
        self.style.italic = self.depth[0] > 0;
        self.style.bold = self.depth[1] > 0;
        self.style.strike = self.depth[2] > 0;
    }
}

/// Только парные литералы внутри блока. Прочий HTML остаётся текстом.
fn underline(spans: &mut Vec<Inline>) {
    if !spans.iter().any(|s| s.style.html && s.text == "<u>") {
        return;
    }
    let mut stack = Vec::new();
    let mut tags = vec![false; spans.len()];
    for (i, s) in spans.iter().enumerate().filter(|(_, s)| s.style.html) {
        match s.text.as_str() {
            "<u>" => stack.push(i),
            "</u>" => {
                if let Some(start) = stack.pop() {
                    tags[start] = true;
                    tags[i] = true;
                }
            }
            _ => {}
        }
    }
    let mut depth = 0;
    let mut tags = tags.into_iter();
    spans.retain_mut(|s| {
        if tags.next() == Some(true) {
            if s.text == "<u>" {
                depth += 1;
            } else {
                depth -= 1;
            }
            false
        } else {
            s.style.underline = depth > 0;
            true
        }
    });
}
