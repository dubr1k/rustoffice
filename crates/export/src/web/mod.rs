//! Заметка Markdown одной веб-страницей.
//!
//! Страница не зависит от других файлов и сети: рисунки лежат внутри, формулы
//! записаны разметкой, сценариев нет. Разметка строится из дерева
//! предпросмотра, поэтому чужой HTML остаётся текстом.

use std::collections::{HashMap, HashSet};

use ro_codecs::base64;
use ro_codecs::xml::{escape_attribute, escape_text};
use ro_i18n::Language;
use ro_markdown::{Block, BlockKind, CellAlignment, Inline, local_picture, note_link, preview};

use crate::Source;
use crate::beside::Beside;
use crate::footnotes::{self, Footnote};
use crate::tags::{Tag, tag};

const STYLE: &str = include_str!("style.css");
/// Даже если разметку подменят, браузер ничего не запросит и не запустит.
const POLICY: &str = "default-src 'none'; img-src data:; style-src 'unsafe-inline'";

/// Готовая страница и признак того, что передано не всё.
pub(crate) fn page(
    source: &Source,
    note: &ro_markdown::Source,
    language: Language,
) -> (String, bool) {
    let blocks = preview(note.text());
    let anchors: HashMap<usize, String> = ro_markdown::anchors(note).into_iter().collect();
    let mut page = Page {
        note,
        names: anchors.values().cloned().collect(),
        anchors,
        notes: footnotes::collect(&blocks),
        cited: Vec::new(),
        pictures: Beside::new(source),
        output: String::new(),
        has_losses: false,
    };
    page.blocks(&blocks);
    page.footnotes(language);
    let mut headings = blocks.iter();
    let heading = headings.find(|block| block.kind == BlockKind::Heading(1));
    let title = heading.map_or_else(|| source.title.clone(), Block::text);
    let (title, tag, body) = (escape_text(title.trim()), language.tag(), page.output);
    let html = format!(
        "<!DOCTYPE html>\n<html lang=\"{tag}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta http-equiv=\"Content-Security-Policy\" content=\"{POLICY}\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n\
         <title>{title}</title>\n<style>\n{STYLE}</style>\n</head>\n<body>\n{body}</body>\n</html>\n"
    );
    (html, page.has_losses)
}

struct Page<'a> {
    note: &'a ro_markdown::Source,
    /// Якоря по месту в исходнике.
    anchors: HashMap<usize, String>,
    names: HashSet<String>,
    notes: Vec<Footnote<'a>>,
    /// Номера сносок в порядке первого упоминания.
    cited: Vec<usize>,
    pictures: Beside<'a>,
    output: String,
    has_losses: bool,
}

impl Page<'_> {
    fn blocks(&mut self, blocks: &[Block]) {
        for block in blocks {
            self.block(block);
        }
    }

    fn block(&mut self, block: &Block) {
        match &block.kind {
            BlockKind::Heading(level) => {
                let level = (*level).clamp(1, 6);
                let id = self.anchors.get(&block.range.start);
                let id = id.filter(|id| !id.is_empty());
                let id = id.map_or(String::new(), |id| {
                    format!(" id=\"{}\"", escape_attribute(id))
                });
                self.wrapped(&format!("h{level}{id}"), block);
            }
            BlockKind::Paragraph => self.wrapped("p", block),
            BlockKind::Quote => self.nested("blockquote", block),
            BlockKind::List(first) => self.list(block, *first),
            BlockKind::Item(task) => {
                let task = task.as_ref().map(|(is_done, _)| *is_done);
                self.output.push_str(match task {
                    None => "<li>",
                    Some(false) => "<li class=\"task\"><input type=\"checkbox\" disabled>",
                    Some(true) => "<li class=\"task\"><input type=\"checkbox\" disabled checked>",
                });
                self.content(block);
                self.output.push_str("</li>\n");
            }
            BlockKind::Code(info) => {
                let language = info.split_whitespace().next();
                let class = language.map_or(String::new(), |language| {
                    format!(" class=\"language-{}\"", escape_attribute(language))
                });
                let text = escape_text(&block.text());
                self.output
                    .push_str(&format!("<pre><code{class}>{text}</code></pre>\n"));
            }
            BlockKind::Table(alignments) => self.table(block, alignments),
            BlockKind::Rule => self.output.push_str("<hr>\n"),
            BlockKind::Html | BlockKind::Metadata => {
                let text = block.text();
                if block.kind == BlockKind::Metadata || tag(&text) != Tag::Comment {
                    let text = escape_text(text.trim_end());
                    self.output.push_str(&format!("<pre>{text}</pre>\n"));
                }
            }
            // Сноски собираются в конце страницы.
            BlockKind::Footnote(_) => {}
            BlockKind::Definition { title } => {
                self.wrapped(if *title { "dt" } else { "dd" }, block);
            }
            BlockKind::Math | BlockKind::Cell | BlockKind::Row { .. } => self.content(block),
        }
    }

    /// `open` — имя элемента вместе со свойствами.
    fn wrapped(&mut self, open: &str, block: &Block) {
        let name = open.split(' ').next().unwrap_or(open);
        self.output.push_str(&format!("<{open}>"));
        self.content(block);
        self.output.push_str(&format!("</{name}>\n"));
    }

    fn nested(&mut self, name: &str, block: &Block) {
        self.output.push_str(&format!("<{name}>\n"));
        self.content(block);
        self.output.push_str(&format!("</{name}>\n"));
    }

    fn content(&mut self, block: &Block) {
        self.inlines(&block.inlines);
        self.blocks(&block.children);
    }

    fn list(&mut self, block: &Block, first: Option<u64>) {
        let children = block.children.first();
        let is_dictionary =
            children.is_some_and(|child| matches!(child.kind, BlockKind::Definition { .. }));
        match first {
            None if is_dictionary => self.nested("dl", block),
            None => self.nested("ul", block),
            Some(first) => {
                let start = match first {
                    1 => String::new(),
                    first => format!(" start=\"{first}\""),
                };
                self.output.push_str(&format!("<ol{start}>\n"));
                self.content(block);
                self.output.push_str("</ol>\n");
            }
        }
    }

    fn table(&mut self, block: &Block, alignments: &[CellAlignment]) {
        self.output.push_str("<table>\n");
        for row in &block.children {
            let is_header = row.kind == BlockKind::Row { header: true };
            let name = if is_header { "th" } else { "td" };
            self.output
                .push_str(if is_header { "<thead><tr>" } else { "<tr>" });
            for (index, cell) in row.children.iter().enumerate() {
                let side = match alignments.get(index) {
                    None | Some(CellAlignment::None) => "",
                    Some(CellAlignment::Left) => " style=\"text-align:left\"",
                    Some(CellAlignment::Center) => " style=\"text-align:center\"",
                    Some(CellAlignment::Right) => " style=\"text-align:right\"",
                };
                self.output.push_str(&format!("<{name}{side}>"));
                self.content(cell);
                self.output.push_str(&format!("</{name}>"));
            }
            self.output.push_str(if is_header {
                "</tr></thead>\n"
            } else {
                "</tr>\n"
            });
        }
        self.output.push_str("</table>\n");
    }

    fn inlines(&mut self, inlines: &[Inline]) {
        // Метки, открытые автором. Они закрываются не позже конца абзаца.
        let mut open: Vec<&'static str> = Vec::new();
        for part in inlines.chunk_by(|a, b| link_of(a) == link_of(b)) {
            let href = part.first().and_then(link_of);
            let href = href.and_then(|target| self.href(target));
            // Чужие метки не должны пересекаться со ссылкой.
            let outside = open.len();
            if let Some(href) = &href {
                let href = escape_attribute(href);
                self.output.push_str(&format!("<a href=\"{href}\">"));
            }
            for inline in part {
                self.inline(inline, &mut open, outside);
            }
            if href.is_some() {
                self.close(&mut open, outside);
                self.output.push_str("</a>");
            }
        }
        self.close(&mut open, 0);
    }

    fn close(&mut self, open: &mut Vec<&'static str>, keep: usize) {
        while open.len() > keep {
            if let Some(name) = open.pop() {
                self.output.push_str(&format!("</{name}>"));
            }
        }
    }

    /// `outside` — сколько меток открыто до ссылки: внутри неё их не закрыть.
    fn inline(&mut self, inline: &Inline, open: &mut Vec<&'static str>, outside: usize) {
        if inline.is_image {
            return self.picture(inline);
        }
        let style = inline.style;
        if style.note {
            return self.mark(&inline.text);
        }
        let text = escape_text(&inline.text);
        if style.html {
            match tag(&inline.text) {
                Tag::Break => self.output.push_str("<br>"),
                Tag::Comment => {}
                Tag::Open(name) => {
                    open.push(name);
                    self.output.push_str(&format!("<{name}>"));
                }
                Tag::Close(name) => {
                    let at = open.iter().rposition(|known| *known == name);
                    if let Some(at) = at.filter(|at| *at >= outside) {
                        self.close(open, at);
                    }
                }
                Tag::Other => self.output.push_str(&text),
            }
            return;
        }
        let mut body = if style.math {
            match &inline.equation {
                Some(equation) => ro_math_format::math(equation, &inline.text, style.display),
                None => {
                    self.has_losses = true;
                    format!("<code>{text}</code>")
                }
            }
        } else if style.code {
            format!("<code>{text}</code>")
        } else {
            text.replace('\n', "<br>\n")
        };
        for (is_on, name) in [
            (style.strike, "del"),
            (style.italic, "em"),
            (style.bold, "strong"),
        ] {
            if is_on {
                body = format!("<{name}>{body}</{name}>");
            }
        }
        self.output.push_str(&body);
    }

    /// Адрес для ссылки. Ссылки на программы и чужие схемы остаются текстом.
    fn href(&self, target: &str) -> Option<String> {
        if crate::is_address(target) {
            return Some(target.trim().to_owned());
        }
        let link = note_link(target)?;
        if link.file.is_none() {
            let place = link.place?;
            // Готовый якорь находится сразу, без разбора всей заметки.
            if self.names.contains(&place) {
                return Some(format!("#{place}"));
            }
            let place = ro_markdown::place_of(self.note, &place)?;
            let anchor = self.anchors.get(&place).filter(|own| !own.is_empty())?;
            return Some(format!("#{anchor}"));
        }
        // Соседний файл по-прежнему откроется, если переехал вместе с заметкой.
        let is_beside = !target.starts_with("[[") && !target.trim().starts_with('/');
        local_picture(target).filter(|_| is_beside)?;
        Some(target.trim().to_owned())
    }

    fn picture(&mut self, inline: &Inline) {
        let target = inline.target.as_deref().unwrap_or_default();
        let bytes = self.pictures.read(target);
        let known = bytes.and_then(|bytes| Some((media_type(&bytes)?, bytes)));
        if let Some((kind, bytes)) = known {
            self.output
                .push_str(&format!("<img src=\"data:{kind};base64,"));
            base64::encode(&bytes, &mut self.output);
            let label = escape_attribute(&inline.text);
            self.output.push_str(&format!("\" alt=\"{label}\">"));
            return;
        }
        self.has_losses = true;
        let label = match inline.text.trim() {
            "" => target,
            label => label,
        };
        let label = escape_text(label);
        // Рисунок из сети читатель откроет сам, если захочет.
        match crate::is_address(target) && inline.link.is_none() {
            true => {
                let href = escape_attribute(target.trim());
                self.output
                    .push_str(&format!("<a href=\"{href}\">[{label}]</a>"));
            }
            false => self.output.push_str(&format!("[{label}]")),
        }
    }

    /// Знак сноски ведёт к её тексту, а текст — обратно к первому знаку.
    fn mark(&mut self, mark: &str) {
        let label = footnotes::label(mark);
        let Some(at) = self.notes.iter().position(|note| note.label == label) else {
            return self.output.push_str(&escape_text(mark));
        };
        let number = match self.cited.iter().position(|known| *known == at) {
            Some(number) => number + 1,
            None => {
                self.cited.push(at);
                self.cited.len()
            }
        };
        self.notes[at].marks += 1;
        let id = match self.notes[at].marks {
            1 => format!(" id=\"fnref-{number}\""),
            _ => String::new(),
        };
        self.output.push_str(&format!(
            "<sup><a href=\"#fn-{number}\"{id}>{number}</a></sup>"
        ));
    }

    fn footnotes(&mut self, language: Language) {
        if self.notes.is_empty() {
            return;
        }
        let title = language.pick("Сноски", "Footnotes");
        self.output.push_str(&format!(
            "<section class=\"notes\" aria-label=\"{title}\">\n<ol>\n"
        ));
        let mut done = 0;
        // Сноска может сослаться на другую, поэтому список растёт по ходу.
        loop {
            if done == self.cited.len() {
                let mut notes = 0..self.notes.len();
                match notes.find(|at| !self.cited.contains(at)) {
                    Some(at) => self.cited.push(at),
                    None => break,
                }
            }
            let at = self.cited[done];
            done += 1;
            self.output.push_str(&format!("<li id=\"fn-{done}\">"));
            let block = self.notes[at].block;
            self.content(block);
            if self.notes[at].marks > 0 {
                self.output
                    .push_str(&format!(" <a href=\"#fnref-{done}\">↩</a>"));
            }
            self.output.push_str("</li>\n");
        }
        self.output.push_str("</ol>\n</section>\n");
    }
}

fn link_of(inline: &Inline) -> Option<&str> {
    match inline.is_image {
        true => inline.link.as_deref(),
        false => inline.target.as_deref(),
    }
}

/// Вид изображения по содержимому. Внутри `img` сценарии SVG не работают.
fn media_type(bytes: &[u8]) -> Option<&'static str> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some("image/png"),
        [0xFF, 0xD8, 0xFF, ..] => Some("image/jpeg"),
        [b'G', b'I', b'F', b'8', ..] => Some("image/gif"),
        [
            b'R',
            b'I',
            b'F',
            b'F',
            _,
            _,
            _,
            _,
            b'W',
            b'E',
            b'B',
            b'P',
            ..,
        ] => Some("image/webp"),
        _ => {
            let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]);
            let head = head.trim_start_matches('\u{FEFF}').trim_start();
            let is_svg = head.starts_with("<svg") || head.starts_with("<?xml");
            (is_svg && head.contains("<svg")).then_some("image/svg+xml")
        }
    }
}
