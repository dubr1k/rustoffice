//! Основной текст: разделы, абзацы и списки.

use ro_manuscript::{Block, Break, NO_LIST, Paragraph, Piece, Section, Start};
use ro_odf::attribute;
use ro_odf::units::length;

use super::{Writer, look, page};

/// Открытые уровни списка.
#[derive(Default)]
struct Nest {
    list: usize,
    /// Сколько списков открыто друг в друге.
    depth: u8,
}

/// Что добавить к стилю первого абзаца раздела.
#[derive(Debug, Clone, Default)]
pub(super) struct Turn {
    pub master: Option<String>,
    pub number: Option<u32>,
}

impl Writer<'_> {
    pub(super) fn body(&mut self) {
        let manuscript = self.manuscript;
        let sections = &manuscript.sections;
        let mut start = 0;
        for (index, section) in sections.iter().enumerate() {
            let is_last = index + 1 == sections.len();
            let end = match is_last {
                true => manuscript.blocks.len(),
                false => section.end.clamp(start, manuscript.blocks.len()),
            };
            self.section(index, section, &manuscript.blocks[start..end]);
            start = end;
        }
        if sections.is_empty() {
            self.blocks(&manuscript.blocks, Turn::default());
        }
    }

    fn section(&mut self, index: usize, section: &Section, blocks: &[Block]) {
        // Раздел внутри страницы отличается только колонками.
        let is_inside = index > 0 && section.start == Start::Continuous;
        let turn = match is_inside {
            true => Turn::default(),
            false => Turn {
                master: Some(page::master_name(index)),
                number: section.number_from,
            },
        };
        if !is_inside || section.columns < 2 {
            return self.blocks(blocks, turn);
        }
        let body = format!(
            " style:family=\"section\"><style:section-properties>{}</style:section-properties>",
            columns(section)
        );
        let style = self.automatic("S", "style:style", &body);
        self.raw(&format!(
            "<text:section{}{}>",
            attribute("text:style-name", &style),
            attribute("text:name", &format!("Section{}", index + 1))
        ));
        self.blocks(blocks, turn);
        self.raw("</text:section>");
    }

    /// Блоки подряд. Поворот страницы получает первый из них.
    pub(super) fn blocks(&mut self, blocks: &[Block], turn: Turn) {
        let mut turn = turn;
        let mut nest = Nest::default();
        if blocks.is_empty() {
            self.paragraph(&Paragraph::default(), &turn);
        }
        for block in blocks {
            let turn = std::mem::take(&mut turn);
            match block {
                Block::Paragraph(paragraph) => {
                    self.nest(&mut nest, paragraph);
                    self.paragraph(paragraph, &turn);
                }
                Block::Table(table) => {
                    self.unnest(&mut nest, 0);
                    self.table(table, &turn);
                }
            }
        }
        self.unnest(&mut nest, 0);
    }

    /// Открывает и закрывает уровни списка перед абзацем.
    fn nest(&mut self, nest: &mut Nest, paragraph: &Paragraph) {
        // Список может стоять и в стиле абзаца.
        let look = self.manuscript.paragraph_look(paragraph);
        let place = look
            .list
            .filter(|(list, _)| *list != NO_LIST && *list < self.manuscript.lists.len());
        let Some((list, level)) = place else {
            return self.unnest(nest, 0);
        };
        let depth = level.min(8) + 1;
        if nest.list != list {
            self.unnest(nest, 0);
        }
        nest.list = list;
        if nest.depth >= depth {
            self.unnest(nest, depth);
            self.raw("</text:list-item><text:list-item>");
            return;
        }
        while nest.depth < depth {
            self.raw("<text:list");
            if nest.depth == 0 {
                self.raw(&attribute("text:style-name", &format!("L{}", list + 1)));
                self.run_count += 1;
                let part = if self.in_band { "m" } else { "" };
                let id = format!("list{part}{}", self.run_count);
                self.raw(&attribute("xml:id", &id));
                // Счёт продолжается после обычного текста.
                if let Some(last) = self.runs.insert(list, id) {
                    self.raw(&attribute("text:continue-list", &last));
                }
            }
            self.raw("><text:list-item>");
            nest.depth += 1;
        }
    }

    fn unnest(&mut self, nest: &mut Nest, depth: u8) {
        while nest.depth > depth {
            self.raw("</text:list-item></text:list>");
            nest.depth -= 1;
        }
    }

    /// Абзац. Разрыв страницы внутри него начинает новый: в строке OpenDocument
    /// такого разрыва не бывает.
    fn paragraph(&mut self, paragraph: &Paragraph, turn: &Turn) {
        let is_turn = |piece: &Piece| matches!(piece, Piece::Break(Break::Page | Break::Column));
        let mut rest = paragraph.pieces.as_slice();
        let mut before = None;
        let mut turn = turn.clone();
        loop {
            let at = rest.iter().position(is_turn);
            let (own, tail) = rest.split_at(at.unwrap_or(rest.len()));
            // Перед разрывом в начале абзаца ставить нечего.
            if at.is_none() || !own.is_empty() || turn.master.is_some() {
                self.line(paragraph, own, before, &std::mem::take(&mut turn));
            }
            let Some((first, after)) = tail.split_first() else {
                return;
            };
            before = Some(match first {
                Piece::Break(Break::Column) => "column",
                _ => "page",
            });
            rest = after;
        }
    }

    fn line(&mut self, paragraph: &Paragraph, pieces: &[Piece], before: Option<&str>, turn: &Turn) {
        let mut look = paragraph.look.clone();
        let mut more = String::new();
        if let Some(kind) = before {
            look.page_break = None;
            more += &attribute("fo:break-before", kind);
        }
        if let Some(number) = turn.number {
            more += &attribute("style:page-number", &number.to_string());
        }
        let style = paragraph.style.as_deref();
        let base = style.map_or_else(|| "Standard".to_owned(), |id| self.style_name(id));
        let properties = look::paragraph(&look, &more);
        // Оформление знака абзаца здесь подействовало бы на весь текст.
        let text = match pieces.is_empty() {
            true => self.text_properties(&paragraph.mark),
            false => String::new(),
        };
        let name = match properties.is_empty() && text.is_empty() && turn.master.is_none() {
            true => base,
            false => {
                let mut body = String::from(" style:family=\"paragraph\"");
                body += &attribute("style:parent-style-name", &base);
                if let Some(master) = &turn.master {
                    body += &attribute("style:master-page-name", master);
                }
                body += &format!(">{properties}{text}");
                self.automatic("P", "style:style", &body)
            }
        };
        let level = self.manuscript.heading(paragraph);
        let tag = if level.is_some() { "text:h" } else { "text:p" };
        self.raw(&format!("<{tag}{}", attribute("text:style-name", &name)));
        if let Some(level) = level {
            self.raw(&attribute("text:outline-level", &level.to_string()));
        }
        self.raw(">");
        self.pieces(pieces);
        self.raw(&format!("</{tag}>"));
    }
}

/// Элемент с колонками или пустая строка.
pub(super) fn columns(section: &Section) -> String {
    let count = section.columns.min(45);
    if count < 2 {
        return String::new();
    }
    let (half, whole) = (length(section.gap / 2), length(section.gap));
    let mut output =
        format!("<style:columns fo:column-count=\"{count}\" fo:column-gap=\"{whole}\">");
    for index in 0..count {
        let start = if index == 0 { "0pt" } else { half.as_str() };
        let end = if index + 1 == count {
            "0pt"
        } else {
            half.as_str()
        };
        output += &format!(
            "<style:column style:rel-width=\"1*\" fo:start-indent=\"{start}\" fo:end-indent=\"{end}\"/>"
        );
    }
    output + "</style:columns>"
}
