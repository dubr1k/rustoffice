//! Страница или её часть в абзацы, списки и таблицы.

mod css;
mod table;
pub(crate) mod tree;

use std::sync::Arc;

use ro_excerpt::{Align, Block, Excerpt, Item, Kind, Look, Paragraph, Picture, Piece, Script};

use css::{Sheet, Style};
use ro_codecs::base64;
use tree::Node;

/// Больше из буфера обмена и файла не читается.
pub const MAX_BYTES: usize = 64 * 1024 * 1024;
/// Глубже настоящие страницы не бывают.
const MAX_DEPTH: usize = 200;
const MAX_LEVEL: u8 = 8;

/// Страница целиком.
#[derive(Debug, Default)]
pub(crate) struct Whole {
    pub excerpt: Excerpt,
    pub title: String,
    /// Сколько рисунков лежит в других файлах.
    pub missing: usize,
}

/// Читает разметку. Сценарии и внешние адреса не открываются.
pub fn read(html: &str) -> Excerpt {
    whole(html).excerpt
}

pub(crate) fn whole(html: &str) -> Whole {
    if html.len() > MAX_BYTES {
        return Whole::default();
    }
    let nodes = tree::parse(html);
    let mut sheet = Sheet::default();
    for node in nodes.iter().filter(|node| node.tag() == "style") {
        for child in &node.children {
            sheet.add(&nodes[*child].text);
        }
    }
    let mut reader = Reader {
        nodes: &nodes,
        sheet: &sheet,
        blocks: Vec::new(),
        paragraph: None,
        item: None,
        after_space: true,
        missing: 0,
    };
    reader.children(0, &Place::default(), 0);
    reader.finish();
    let title = nodes.iter().find(|node| node.tag() == "title");
    let texts = title.into_iter().flat_map(|title| &title.children);
    let title: String = texts.map(|child| nodes[*child].text.as_str()).collect();
    Whole {
        excerpt: Excerpt {
            blocks: reader.blocks,
        },
        title: title.split_whitespace().collect::<Vec<_>>().join(" "),
        missing: reader.missing,
    }
}

/// Что вложенный элемент получает от внешнего.
#[derive(Debug, Clone, Default)]
struct Place {
    look: Look,
    kind: Kind,
    align: Option<Align>,
    /// Уровень открытого списка с нуля и есть ли у него номера.
    list: Option<Item>,
    is_preserved: bool,
}

struct Reader<'a> {
    nodes: &'a [Node],
    sheet: &'a Sheet,
    blocks: Vec<Block>,
    paragraph: Option<Paragraph>,
    /// Пункт, который начнёт следующий абзац.
    item: Option<Item>,
    /// Следующий пробел лишний: строка началась или пробел уже стоит.
    after_space: bool,
    missing: usize,
}

impl<'a> Reader<'a> {
    fn children(&mut self, id: usize, place: &Place, depth: usize) {
        for child in &self.nodes[id].children {
            self.node(*child, place, depth + 1);
        }
    }

    fn node(&mut self, id: usize, place: &Place, depth: usize) {
        let node = &self.nodes[id];
        if depth > MAX_DEPTH {
            return;
        }
        if node.is_text() {
            return self.text(&node.text, place);
        }
        let tag = node.tag();
        if matches!(
            tag,
            "head"
                | "script"
                | "style"
                | "title"
                | "template"
                | "noscript"
                | "iframe"
                | "object"
                | "svg"
                | "math"
                | "select"
                | "textarea"
                | "button"
                | "video"
                | "audio"
        ) {
            return;
        }
        let style = (self.sheet).style(tag, node.attribute("class"), node.attribute("style"));
        if style.is_hidden {
            return;
        }
        if style.is_marker {
            return self.marker(id);
        }
        let mut inner = place.clone();
        change(&mut inner, node, &style);
        match tag {
            "br" => {
                self.open(place).push("\n", &shown(&place.look));
                self.after_space = true;
            }
            "img" => self.picture(node, place),
            "table" => {
                self.finish();
                let table = self.table(id, &inner, depth);
                if !table.rows.is_empty() {
                    self.blocks.push(Block::Table(table));
                }
            }
            "ul" | "ol" => {
                self.finish();
                let level = place.list.map_or(0, |list| (list.level + 1).min(MAX_LEVEL));
                inner.list = Some(Item {
                    level,
                    is_numbered: tag == "ol",
                });
                self.children(id, &inner, depth);
                self.finish();
            }
            "li" => {
                self.finish();
                self.item = inner.list.or(Some(Item {
                    level: 0,
                    is_numbered: false,
                }));
                self.block(id, &mut inner, depth);
                self.item = None;
            }
            _ if is_block(tag) => {
                self.finish();
                if let Some(level) = style.word_level {
                    self.item = Some(Item {
                        level: level.saturating_sub(1).min(MAX_LEVEL),
                        is_numbered: false,
                    });
                }
                self.block(id, &mut inner, depth);
                if style.word_level.is_some() {
                    self.item = None;
                }
            }
            _ => self.children(id, &inner, depth),
        }
    }

    fn block(&mut self, id: usize, inner: &mut Place, depth: usize) {
        // Фон блока — не выделение текста цветом.
        inner.look.background = None;
        self.children(id, inner, depth);
        self.finish();
    }

    fn open(&mut self, place: &Place) -> &mut Paragraph {
        let item = &mut self.item;
        self.paragraph.get_or_insert_with(|| Paragraph {
            kind: place.kind,
            item: item.take(),
            align: place.align,
            pieces: Vec::new(),
        })
    }

    fn text(&mut self, text: &str, place: &Place) {
        let look = shown(&place.look);
        if place.is_preserved {
            let text = text.replace("\r\n", "\n").replace('\r', "\n");
            // Перевод строки сразу после `<pre>` парсер уже убрал.
            if !text.is_empty() {
                self.after_space = text.ends_with([' ', '\n']);
                self.open(place).push(&text, &look);
            }
            return;
        }
        let mut output = String::with_capacity(text.len());
        for symbol in text.chars() {
            let is_space = matches!(symbol, ' ' | '\t' | '\n' | '\r' | '\x0C');
            if !is_space {
                output.push(symbol);
            } else if !self.after_space {
                output.push(' ');
            }
            self.after_space = is_space;
        }
        if !output.is_empty() {
            self.open(place).push(&output, &look);
        }
    }

    /// Маркер, который Word записал текстом. По нему видно, есть ли номера.
    fn marker(&mut self, id: usize) {
        let mut text = String::new();
        self.collect(id, &mut text, 0);
        let text = text.trim_matches(|symbol: char| symbol.is_whitespace());
        // Кружок второго уровня Word набирает буквой «o».
        let is_numbered = text != "o" && text.chars().any(char::is_alphanumeric);
        if let Some(item) = &mut self.item {
            item.is_numbered = is_numbered;
        }
    }

    fn collect(&self, id: usize, output: &mut String, depth: usize) {
        output.push_str(&self.nodes[id].text);
        for child in &self.nodes[id].children {
            if depth < MAX_DEPTH {
                self.collect(*child, output, depth + 1);
            }
        }
    }

    /// Рисунок, записанный прямо в странице. Чужой адрес не открывается.
    fn picture(&mut self, node: &Node, place: &Place) {
        let source = node.attribute("src").unwrap_or_default().trim();
        let data = source
            .strip_prefix("data:image/")
            .and_then(|rest| rest.split_once(','))
            .filter(|(kind, _)| kind.ends_with(";base64"))
            .and_then(|(_, data)| base64::decode(data));
        let Some(data) = data.filter(|data| !data.is_empty()) else {
            self.missing += 1;
            return;
        };
        let side = |name: &str| {
            let value = node.attribute(name)?.trim().trim_end_matches("px");
            let pixels: f32 = value.parse().ok()?;
            (pixels > 0.0 && pixels < 20_000.0).then_some(pixels * 0.75)
        };
        let picture = Picture {
            data: Arc::from(data),
            description: node.attribute("alt").unwrap_or_default().to_owned(),
            size: side("width").zip(side("height")),
        };
        self.open(place).pieces.push(Piece::Picture(picture));
        self.after_space = false;
    }

    fn finish(&mut self) {
        self.after_space = true;
        let Some(mut paragraph) = self.paragraph.take() else {
            return;
        };
        if let Some(Piece::Text(text, _)) = paragraph.pieces.last_mut() {
            if text.ends_with(' ') && paragraph.kind != Kind::Code {
                text.pop();
            }
            // Последний `<br>` блока новой строки не начинает.
            if text.ends_with('\n') {
                text.pop();
            }
        }
        let is_blank = |piece: &Piece| match piece {
            Piece::Text(text, _) => text.chars().all(char::is_whitespace),
            Piece::Picture(_) => false,
        };
        if paragraph.kind != Kind::Code && paragraph.pieces.iter().all(is_blank) {
            paragraph.pieces.clear();
        }
        if let Kind::Heading(_) = paragraph.kind {
            // Вид заголовка задаёт стиль документа, куда его вставят.
            for piece in &mut paragraph.pieces {
                if let Piece::Text(_, look) = piece {
                    (look.bold, look.size, look.font, look.color) = (false, None, None, None);
                }
            }
        }
        paragraph
            .pieces
            .retain(|piece| !matches!(piece, Piece::Text(text, _) if text.is_empty()));
        self.blocks.push(Block::Paragraph(paragraph));
    }
}

fn is_block(tag: &str) -> bool {
    matches!(
        tag,
        "html"
            | "body"
            | "p"
            | "div"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "blockquote"
            | "pre"
            | "address"
            | "article"
            | "aside"
            | "section"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "figure"
            | "figcaption"
            | "center"
            | "dl"
            | "dt"
            | "dd"
            | "hr"
            | "form"
            | "fieldset"
            | "details"
            | "summary"
            | "caption"
    )
}

/// Оформление, которое в документе имеет смысл. Чёрный текст на белом —
/// обычный вид страницы, а не выбор автора.
fn shown(look: &Look) -> Look {
    let mut look = look.clone();
    look.color = look.color.filter(|color| *color != [0; 3]);
    look.background = look.background.filter(|color| *color != [255; 3]);
    if look.code {
        (look.font, look.size) = (None, None);
    }
    look
}

/// Учитывает метку, её атрибуты и стиль.
fn change(place: &mut Place, node: &Node, style: &Style) {
    let look = &mut place.look;
    match node.tag() {
        "b" | "strong" | "th" | "dt" => look.bold = true,
        "i" | "em" | "cite" | "dfn" | "var" => look.italic = true,
        "u" | "ins" => look.underline = true,
        "s" | "strike" | "del" => look.strike = true,
        "sub" => look.script = Some(Script::Below),
        "sup" => look.script = Some(Script::Above),
        "mark" => look.background = Some([255, 255, 0]),
        "code" | "kbd" | "samp" | "tt" => look.code = true,
        "a" => {
            let address = node.attribute("href").map(str::trim);
            let is_known = |address: &&str| {
                let lower = address.to_ascii_lowercase();
                ["http://", "https://", "mailto:", "ftp://"]
                    .iter()
                    .any(|start| lower.starts_with(start))
            };
            look.link = address.filter(is_known).map(str::to_owned);
        }
        "font" => {
            let color = node.attribute("color").map(str::to_ascii_lowercase);
            look.color = color.as_deref().and_then(css::color).or(look.color);
            if let Some(face) = node.attribute("face") {
                let first = face.split(',').next().unwrap_or_default().trim();
                look.font = (!first.is_empty()).then(|| first.to_owned());
            }
        }
        "blockquote" => place.kind = Kind::Quote,
        "pre" => (place.kind, place.is_preserved) = (Kind::Code, true),
        "center" => place.align = Some(Align::Center),
        tag => {
            if let Some(level) = tag.strip_prefix('h').and_then(|level| level.parse().ok()) {
                place.kind = Kind::Heading(level);
            }
        }
    }
    if is_block(node.tag()) || matches!(node.tag(), "td" | "th" | "tr" | "li") {
        let align = node.attribute("align").and_then(css::align);
        place.align = style.align.or(align).or(place.align);
    }
    style.apply(&mut place.look);
    place.is_preserved = style.is_preserved.unwrap_or(place.is_preserved);
}

#[cfg(test)]
mod tests;
