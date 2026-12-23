//! Рисунки и таблицы с подписями, части рисунка и колонки `minipage` рядом.

use std::rc::Rc;

use ro_manuscript::{Align, Block, Cell, Piece, Row, Table, TextLook};

use crate::count::Digits;
use crate::engine::{Contents, Engine};
use crate::flow::{Flow, Panel};
use crate::measure::twips;
use crate::table::natural;
use crate::token::{Kind, Token, trim};

/// Плавающее окружение, внутри которого стоит текст.
#[derive(Debug, Clone)]
pub(crate) struct Float {
    pub counter: Rc<str>,
    /// Счётчик части, если текст стоит внутри неё.
    part: Option<&'static str>,
    /// Первый блок окружения.
    start: usize,
    /// Подпись уже была: у следующих частей номер того же рисунка.
    has_caption: bool,
}

/// Знак между номером и текстом подписи.
pub(crate) const SEPARATOR: &str = ": ";

/// Счётчик окружения. `None` — окружение не плавающее.
fn counter(name: &str) -> Option<&'static str> {
    Some(match name.trim_end_matches('*') {
        "figure" | "wrapfigure" | "sidewaysfigure" | "SCfigure" | "floatingfigure"
        | "marginfigure" => "figure",
        "table" | "wraptable" | "sidewaystable" | "SCtable" | "margintable" => "table",
        "listing" => "lstlisting",
        "algorithm" => "algorithm",
        _ => return None,
    })
}

impl Engine<'_> {
    pub(crate) fn begin_float(&mut self, name: &str) -> bool {
        if matches!(
            name,
            "subfigure" | "subtable" | "minipage" | "subcaptionblock"
        ) {
            self.begin_panel(name);
            return true;
        }
        let Some(counter) = counter(name) else {
            return false;
        };
        self.optional();
        if name.starts_with("wrap") || name.starts_with("floating") {
            self.required();
            self.optional();
            let width = self.required();
            let width = twips(self.amount(&width));
            if width > 200 {
                self.scope.width = width.min(self.scope.width);
            }
            self.scope.align = Some(Align::Center);
        }
        if !self.in_body {
            return true;
        }
        self.settle_item();
        self.interrupt();
        self.need_counter(counter);
        for part in ["subfigure", "subtable"] {
            self.need_counter(part);
            self.set(part, 0);
        }
        self.flow.before = self.flow.before.max(twips(12.0));
        (self.scope.start, self.scope.end) = (0, 0);
        self.scope.first = Some(0);
        self.scope.mark = None;
        self.scope.float = Some(Float {
            counter: counter.into(),
            part: None,
            start: self.flow.blocks.len(),
            has_caption: false,
        });
        true
    }

    pub(crate) fn end_float(&mut self, name: &str) -> bool {
        if counter(name).is_none() {
            return false;
        }
        if !self.in_body {
            return true;
        }
        self.settle_item();
        self.interrupt();
        // Рисунок не отрывается от подписи.
        let start = self
            .scope
            .float
            .as_ref()
            .map_or(usize::MAX, |own| own.start);
        let end = self.flow.blocks.len().saturating_sub(1);
        if let Some(blocks) = self.flow.blocks.get_mut(start..end) {
            for block in blocks {
                if let Block::Paragraph(paragraph) = block {
                    paragraph.look.keep_next = Some(true);
                }
            }
        }
        self.flow.before = self.flow.before.max(twips(12.0));
        true
    }

    /// Счётчик, который появляется вместе с первым своим окружением.
    pub(crate) fn need_counter(&mut self, name: &str) {
        if !self.counters.contains_key(name) {
            self.add_counter(name.into(), None);
        }
    }

    pub(crate) fn float_command(&mut self, name: &str) -> bool {
        match name {
            "caption" | "captionof" | "subcaption" | "bicaption" => {
                let kind = (name == "captionof").then(|| self.name());
                let is_plain = self.star();
                self.optional();
                let text = self.required();
                if name == "bicaption" {
                    self.optional();
                    self.required();
                }
                let kind = match name {
                    "subcaption" => Some("subfigure".to_owned()),
                    _ => kind,
                };
                self.caption(kind.as_deref(), is_plain, text);
            }
            "subfloat" | "subfigure" | "subtable" | "subcaptionbox" => {
                self.star();
                let text = match name {
                    "subcaptionbox" => Some(self.required()),
                    _ => self.optional(),
                };
                let mut width = None;
                if name == "subcaptionbox" {
                    width = self.optional().map(|own| twips(self.amount(&own)));
                    self.optional();
                }
                let content = self.required();
                self.small_panel(content, text, width);
            }
            "captionsetup" => {
                self.optional();
                let options = self.required();
                for (key, value) in self.settings(&options) {
                    let value = crate::token::source(&value.unwrap_or_default());
                    let separator = match (key.as_str(), value.as_str()) {
                        ("labelsep", "period") => ". ",
                        ("labelsep", "endash") => " – ",
                        ("labelsep", "space" | "quad") => "\u{2003}",
                        ("labelsep", "newline") => "\n",
                        ("labelsep", "none") => "",
                        ("labelsep", _) => SEPARATOR,
                        _ => continue,
                    };
                    self.separator = separator;
                }
            }
            "lstlistoflistings" | "listoflistings" => {
                let label = self.word("lstlistingname");
                self.list_captions("lstlistoflistings", label);
            }
            "listofalgorithms" => {
                let label = self.word("algorithmname");
                self.list_captions("listofalgorithms", label);
            }
            _ => return false,
        }
        true
    }

    fn list_captions(&mut self, title: &str, label: String) {
        if !self.in_body || self.depth > 0 {
            return;
        }
        let title = self.word(title);
        self.contents_of(&title, Contents::Captions(label));
    }

    /// Подпись под рисунком или над таблицей. Номер считает поле Word, чтобы
    /// подпись попала в список иллюстраций.
    pub(crate) fn caption(&mut self, kind: Option<&str>, is_plain: bool, text: Vec<Token>) {
        if !self.in_body {
            return;
        }
        let own = self.scope.float.as_ref().map(|own| match own.part {
            Some(part) => part.into(),
            None => own.counter.clone(),
        });
        let counter: Rc<str> = match kind {
            Some(kind) => kind.into(),
            None => own.unwrap_or_else(|| "table".into()),
        };
        self.settle_item();
        self.interrupt();
        self.need_counter(&counter);
        let mut pieces = Vec::new();
        let look = TextLook::default();
        if counter.starts_with("sub") {
            if !is_plain {
                let letter = self.part_number(&counter);
                ro_manuscript::push(&mut pieces, &format!("({letter}) "), &look);
            }
        } else if !is_plain {
            self.step(&counter);
            self.mark(&counter);
            pieces = self.caption_number(&counter);
            if !trim(&text).is_empty() {
                ro_manuscript::push(&mut pieces, self.separator, &look);
            }
            if let Some(float) = &mut self.scope.float {
                float.has_caption = true;
            }
        }
        let words = self.caption_text(text);
        let has_text = !words.is_empty();
        pieces.extend(words);
        if !has_text && pieces.is_empty() {
            return;
        }
        self.styled("Caption", pieces);
        let (room, em) = (self.width(), self.em());
        if let Some(block) = self.flow.blocks.last_mut() {
            // Длинная подпись выравнивается как обычный текст.
            let is_long = natural(std::slice::from_ref(block), em) > room;
            if let Block::Paragraph(paragraph) = block {
                let align = if is_long {
                    Align::Justify
                } else {
                    Align::Center
                };
                paragraph.look.align = Some(align);
            }
        }
        self.flow.is_tight = true;
    }

    /// Слово и номер: `Рис. 2.1`.
    fn caption_number(&mut self, counter: &str) -> Vec<Piece> {
        let look = TextLook::default();
        let word = match counter {
            "lstlisting" => self.word("lstlistingname"),
            _ => self.word(&format!("{counter}name")),
        };
        let mut pieces = Vec::new();
        ro_manuscript::push(&mut pieces, &format!("{word}\u{A0}"), &look);
        let value = self.value(counter);
        let shown = self.shown(counter);
        let label = word.split_whitespace().collect::<Vec<_>>().join("_");
        let last = self.last_captions.insert(counter.into(), value);
        match shown.strip_suffix(&value.to_string()) {
            Some(before) => {
                ro_manuscript::push(&mut pieces, before, &look);
                // В книге счёт начинается заново с каждой главы.
                let is_tied = !before.is_empty() && self.page.has_chapters;
                let is_next = value == last.unwrap_or(0) + 1;
                let restart = match is_tied {
                    true if is_next || value == 1 => " \\s 1".to_owned(),
                    false if is_next => String::new(),
                    _ => format!(" \\r {value}"),
                };
                let code = format!("SEQ {label} \\* ARABIC{restart}");
                let shown = vec![Piece::Text(value.to_string(), look)];
                pieces.push(Piece::Field(code, shown));
            }
            None => {
                // Номер буквой поле не посчитает, но в список подпись попадёт.
                pieces.push(Piece::Field(format!("SEQ {label} \\h"), Vec::new()));
                ro_manuscript::push(&mut pieces, &shown, &look);
            }
        }
        pieces
    }

    fn caption_text(&mut self, text: Vec<Token>) -> Vec<Piece> {
        self.open("");
        self.scope.look = TextLook::default();
        let pieces = self.inline(text);
        self.close();
        pieces
    }

    /// Буква части рисунка. Метка части называет и сам рисунок: `2а`.
    fn part_number(&mut self, counter: &str) -> String {
        self.step(counter);
        let letter = Digits::LowerLetter.write(self.value(counter));
        let float = self.scope.float.clone();
        let whole = float.map(|own| {
            let value = self.value(&own.counter);
            // Подпись всего рисунка обычно стоит после частей.
            self.set(&own.counter, value + i64::from(!own.has_caption));
            let shown = self.shown(&own.counter);
            self.set(&own.counter, value);
            (shown, own.counter)
        });
        let (shown, kind) = whole.unwrap_or_else(|| (String::new(), counter.into()));
        self.scope.mark = Some((format!("{shown}{letter}"), kind));
        letter
    }

    // Части рядом.

    fn begin_panel(&mut self, name: &str) {
        self.optional();
        self.optional();
        self.optional();
        let width = self.required();
        let width = twips(self.amount(&width));
        if !self.in_body {
            return;
        }
        // Часть после текста в той же строке начинает новую.
        if self.flow.panels.is_empty() {
            self.settle_item();
            self.interrupt();
        }
        let room = self.width().max(200);
        self.scope.width = if width > 100 { width.min(room) } else { room };
        (self.scope.start, self.scope.end) = (0, 0);
        self.scope.first = Some(0);
        self.scope.align = None;
        if name.starts_with("sub") {
            self.scope.align = Some(Align::Center);
            if let Some(float) = &mut self.scope.float {
                // Подпись внутри части относится к ней, а не к рисунку.
                float.part = Some(match name {
                    "subtable" => "subtable",
                    _ => "subfigure",
                });
            }
        }
        self.scope.is_panel = true;
        let outer = std::mem::take(&mut self.flow);
        self.outer.push(outer);
        self.depth += 1;
    }

    /// Содержимое части, пока действует её вид.
    pub(crate) fn finish_panel(&mut self) -> Panel {
        self.settle_item();
        self.settle_panels();
        self.flow.close();
        let own = std::mem::replace(&mut self.flow, self.outer.pop().unwrap_or_default());
        self.depth = self.depth.saturating_sub(1);
        let Flow { blocks, marks, .. } = own;
        self.flow.marks.extend(marks);
        Panel {
            width: self.scope.width,
            blocks,
        }
    }

    /// Ставит часть рядом с предыдущими. Во всю ширину строки она просто
    /// продолжает текст.
    pub(crate) fn add_panel(&mut self, panel: Panel) {
        if panel.blocks.is_empty() {
            return;
        }
        let is_whole = panel.width >= self.width() * 19 / 20;
        if is_whole {
            self.settle_panels();
            let before = std::mem::take(&mut self.flow.before);
            for (index, mut block) in panel.blocks.into_iter().enumerate() {
                if let (0, Block::Paragraph(own)) = (index, &mut block) {
                    let known = own.look.before.unwrap_or(0);
                    own.look.before = Some(known.max(before));
                }
                self.block(block);
            }
            return;
        }
        self.flow.panels.push(panel);
    }

    fn small_panel(&mut self, content: Vec<Token>, text: Option<Vec<Token>>, width: Option<i32>) {
        if !self.in_body {
            return;
        }
        self.open("");
        self.scope.align = Some(Align::Center);
        self.scope.first = Some(0);
        let mut tokens = content;
        if let Some(text) = text {
            tokens.push(Token::command("subcaption", self.place));
            tokens.push(Token::new(Kind::Open, self.place));
            tokens.extend(text);
            tokens.push(Token::new(Kind::Close, self.place));
        }
        let blocks = self.blocks(tokens);
        self.close();
        let own = natural(&blocks, self.em()) + twips(6.0);
        let width = width.unwrap_or(own).clamp(200, self.width().max(200));
        self.add_panel(Panel { width, blocks });
    }

    /// Ставит накопленные части строками таблицы без линий.
    pub(crate) fn settle_panels(&mut self) {
        let panels = std::mem::take(&mut self.flow.panels);
        if panels.is_empty() {
            return;
        }
        let room = self.width();
        let mut rows: Vec<Vec<Panel>> = Vec::new();
        for panel in panels {
            // Небольшой перебор — это пробелы между частями.
            let fits = rows.last().is_some_and(|row| {
                let used: i32 = row.iter().map(|own| own.width).sum();
                used + panel.width <= room + room / 20
            });
            match rows.last_mut().filter(|_| fits) {
                Some(row) => row.push(panel),
                None => rows.push(vec![panel]),
            }
        }
        for row in rows {
            let used: i32 = row.iter().map(|own| own.width).sum();
            let count = row.len() as i32;
            let rest = (room - used) / count.max(1);
            let widths = row.iter().map(|own| (own.width + rest).max(100));
            let table = Table {
                widths: widths.collect(),
                align: Some(Align::Center),
                margins: Some([0, 60, 0, 60]),
                rows: vec![Row {
                    cells: row
                        .into_iter()
                        .map(|own| Cell {
                            columns: 1,
                            blocks: own.blocks,
                            ..Cell::default()
                        })
                        .collect(),
                    ..Row::default()
                }],
                ..Table::default()
            };
            self.block(Block::Table(table));
        }
        self.flow.is_tight = true;
    }
}
