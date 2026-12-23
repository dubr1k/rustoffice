//! Титул, разделы, оглавление и теоремы.

use std::rc::Rc;

use ro_manuscript::{Align, Block, Break, Paragraph, ParagraphLook, Piece, TextLook};
use ro_properties::Property;

use crate::count::Digits;
use crate::define::{Definition, Theorem};
use crate::engine::{Contents, Engine};
use crate::faces::half_points;
use crate::measure::twips;
use crate::token::{Kind, Token, split, trim};

/// Разделы по порядку. Уровень считается от главы.
const SECTIONS: [&str; 6] = [
    "chapter",
    "section",
    "subsection",
    "subsubsection",
    "paragraph",
    "subparagraph",
];

impl Engine<'_> {
    pub(crate) fn structure_command(&mut self, name: &str) -> bool {
        if let Some(level) = SECTIONS.iter().position(|own| *own == name) {
            self.section(level);
            return true;
        }
        match name {
            "part" => self.part(),
            "title" | "author" | "date" | "subtitle" | "institute" => {
                self.optional();
                let text = self.required();
                self.front.insert(name.into(), text);
            }
            "and" => self.end_paragraph(),
            "maketitle" => self.title(),
            "thanks" => {
                let text = self.required();
                self.footnote(text);
            }
            "appendix" | "appendices" => self.appendix(),
            "tableofcontents" => self.contents("contentsname"),
            "listoffigures" => self.contents("listfigurename"),
            "listoftables" => self.contents("listtablename"),
            "addcontentsline" => {
                self.required();
                let kind = self.name();
                self.required();
                self.list_heading(&kind);
            }
            "newtheorem" => self.new_theorem(),
            "theoremstyle" => {
                let own = self.name();
                self.flags.insert("theorem@upright".into(), own != "plain");
            }
            "qed" | "qedsymbol" | "qedhere" => self.write("\u{2003}□"),
            _ => return false,
        }
        true
    }

    /// Уровень заголовка Word с единицы: в статье глав нет.
    fn heading(&self, level: usize) -> usize {
        match self.page.has_chapters {
            true => level + 1,
            false => level.max(1),
        }
    }

    fn section(&mut self, level: usize) {
        let is_plain = self.star();
        self.optional();
        let title = self.required();
        if !self.in_body {
            return;
        }
        self.settle_item();
        // Четвёртый и пятый уровни стоят в начале самого абзаца.
        if level >= 4 {
            return self.run_in(title);
        }
        self.flow.close();
        let counter = SECTIONS[level];
        let depth = usize::try_from(self.value("secnumdepth")).unwrap_or(0);
        let is_numbered = !is_plain && level <= depth && (level > 0 || self.page.is_main);
        let mut number = String::new();
        if is_numbered {
            self.step(counter);
            self.mark(counter);
            number = self.shown(counter);
        }
        let mut pieces = Vec::new();
        if level == 0 {
            self.flow.has_page_break = true;
            if is_numbered {
                let word = match self.page.is_appendix {
                    true => "appendixname",
                    false => "chaptername",
                };
                let word = self.word(word);
                ro_manuscript::push(
                    &mut pieces,
                    &format!("{word}\u{A0}{number}"),
                    &TextLook::default(),
                );
                pieces.push(Piece::Break(Break::Line));
            }
        } else if !number.is_empty() {
            number.push('\u{2003}');
            ro_manuscript::push(&mut pieces, &number, &TextLook::default());
        }
        pieces.extend(self.heading_text(title));
        let level = self.heading(level);
        let style = match is_plain {
            true => format!("Unnumbered{level}"),
            false => format!("Heading{level}"),
        };
        self.styled(&style, pieces);
        self.flow.is_after_heading = true;
    }

    /// Заголовок в начале абзаца.
    fn run_in(&mut self, title: Vec<Token>) {
        self.end_paragraph();
        self.flow.before = self.flow.before.max(twips(9.0));
        self.flow.is_tight = true;
        self.open("");
        self.scope.look.bold = Some(true);
        for piece in self.inline(title) {
            self.piece(piece);
        }
        self.write("\u{2003}");
        self.close();
    }

    /// Собирает заголовок без оформления, которое даёт его стиль.
    fn heading_text(&mut self, tokens: Vec<Token>) -> Vec<Piece> {
        self.open("");
        self.scope.look = TextLook::default();
        let pieces = self.inline(tokens);
        self.close();
        pieces
    }

    /// Абзац со своим стилем.
    pub(crate) fn styled(&mut self, style: &str, pieces: Vec<Piece>) {
        let has_page_break = std::mem::take(&mut self.flow.has_page_break);
        let mut all = std::mem::take(&mut self.flow.marks);
        all.extend(pieces);
        self.flow.before = 0;
        self.flow.is_tight = false;
        let paragraph = Paragraph {
            style: Some(style.to_owned()),
            look: ParagraphLook {
                page_break: has_page_break.then_some(true),
                ..ParagraphLook::default()
            },
            pieces: all,
            origin: self.origin(),
            ..Paragraph::default()
        };
        self.flow.blocks.push(Block::Paragraph(paragraph));
    }

    fn part(&mut self) {
        let is_plain = self.star();
        self.optional();
        let title = self.required();
        if !self.in_body {
            return;
        }
        self.settle_item();
        self.flow.close();
        self.flow.has_page_break = self.page.has_chapters;
        let mut pieces = Vec::new();
        if !is_plain {
            self.step("part");
            self.mark("part");
            let label = format!("{}\u{A0}{}", self.word("partname"), self.shown("part"));
            ro_manuscript::push(&mut pieces, &label, &TextLook::default());
            pieces.push(Piece::Break(Break::Line));
        }
        pieces.extend(self.heading_text(title));
        self.styled("Part", pieces);
        self.flow.is_after_heading = true;
    }

    /// Заголовок без номера, который всё же нужен в оглавлении.
    fn list_heading(&mut self, kind: &str) {
        self.flow.close();
        let Some(level) = SECTIONS.iter().position(|own| *own == kind) else {
            return;
        };
        let level = self.heading(level);
        if let Some(paragraph) = self.flow.last_paragraph()
            && let Some(style) = &mut paragraph.style
            && style.starts_with("Unnumbered")
        {
            *style = format!("Heading{level}");
        }
    }

    fn appendix(&mut self) {
        let counter = match self.page.has_chapters {
            true => "chapter",
            false => "section",
        };
        self.set(counter, 0);
        self.page.is_appendix = true;
        let place = self.place;
        let letters = match self.scope.tongue {
            crate::words::Tongue::Russian => Digits::UpperRussian,
            _ => Digits::UpperLetter,
        };
        let name = if letters == Digits::UpperRussian {
            "Asbuk"
        } else {
            "Alph"
        };
        let mut body = vec![Token::command(name, place), Token::new(Kind::Open, place)];
        body.extend(crate::token::plain(counter, place));
        body.push(Token::new(Kind::Close, place));
        self.define_plain(&format!("the{counter}"), body);
    }

    /// Слово, которое документ мог переименовать.
    pub(crate) fn word(&mut self, name: &str) -> String {
        let token = Token::command(name, self.place);
        self.flat(&[token])
    }

    fn contents(&mut self, title: &str) {
        if !self.in_body || self.depth > 0 {
            return;
        }
        let kind = match title {
            "contentsname" => {
                let depth = self.value("tocdepth").clamp(0, 5) as usize;
                Contents::Headings(self.heading(depth).min(9) as u8)
            }
            "listfigurename" => Contents::Captions(self.word("figurename")),
            _ => Contents::Captions(self.word("tablename")),
        };
        let title = self.word(title);
        self.contents_of(&title, kind);
    }

    /// Заголовок и место списка, строки которого поставит Writer.
    pub(crate) fn contents_of(&mut self, title: &str, kind: Contents) {
        self.settle_item();
        self.flow.close();
        self.flow.has_page_break |= self.page.has_chapters;
        let mut pieces = Vec::new();
        ro_manuscript::push(&mut pieces, title, &TextLook::default());
        self.styled("Unnumbered1", pieces);
        self.contents.push((self.flow.blocks.len(), kind));
        self.flow.is_after_heading = true;
    }

    fn title(&mut self) {
        let part = |engine: &Self, name: &str| engine.front.get(name).cloned();
        let (title, author) = (part(self, "title"), part(self, "author"));
        for (own, property) in [(&title, Property::Title), (&author, Property::Author)] {
            let words = own.clone().map(|own| {
                // Сноски и переносы в сведения о файле не идут.
                let parts = split(&own, |token| {
                    token.is_command("thanks") || token.is_command("\\")
                });
                let first = parts.into_iter().next().unwrap_or_default();
                split(&first, |token| token.is_command("and"))
            });
            let words: Vec<String> = words
                .unwrap_or_default()
                .iter()
                .map(|own| self.flat(own))
                .collect();
            if self.properties.get(property).is_empty() {
                self.properties.set(property, &words.join(", "));
            }
        }
        if !self.in_body {
            return;
        }
        let date = part(self, "date");
        let date = date.unwrap_or_else(|| vec![Token::command("today", self.place)]);
        self.flow.close();
        self.open("");
        self.scope.align = Some(Align::Center);
        let is_page = self.page.has_title_page;
        self.flow.before = twips(if is_page { 150.0 } else { 20.0 });
        let parts = [
            (title, "LARGE", 0.0),
            (part(self, "subtitle"), "large", 6.0),
            (author, "large", 14.0),
            (part(self, "institute"), "normalsize", 6.0),
            (Some(date), "large", 10.0),
        ];
        for (index, (own, size, before)) in parts.into_iter().enumerate() {
            let Some(own) = own.filter(|own| !trim(own).is_empty()) else {
                continue;
            };
            self.flow.before += twips(before);
            self.scope.look.half_points = self.faces.size(size).map(half_points);
            for block in self.blocks(own) {
                self.title_block(block, index == 0);
            }
        }
        self.close();
        self.flow.before = twips(20.0);
        if is_page {
            self.flow.has_page_break = true;
            self.page.has_bare_first = true;
        }
        self.flow.is_tight = false;
        self.flow.is_after_heading = true;
    }

    /// Строка титула. Промежуток перед ней задаёт титул, а не её текст.
    fn title_block(&mut self, mut block: Block, is_title: bool) {
        if let Block::Paragraph(paragraph) = &mut block {
            let before = std::mem::take(&mut self.flow.before);
            if before > 0 {
                paragraph.look.before = Some(before);
            }
            if is_title {
                paragraph.style = Some("Title".to_owned());
            }
        }
        self.block(block);
    }

    pub(crate) fn begin_structure(&mut self, name: &str) -> bool {
        match name {
            "abstract" => {
                self.settle_item();
                self.flow.close();
                let small = self.faces.size("small").map(half_points);
                let word = self.word("abstractname");
                let mut pieces = Vec::new();
                ro_manuscript::push(&mut pieces, &word, &TextLook::default());
                self.styled("AbstractTitle", pieces);
                self.scope.look.half_points = small;
                self.scope.start += twips(25.0);
                self.scope.end += twips(25.0);
            }
            "titlepage" => {
                self.flow.close();
                self.page.has_bare_first |= self.flow.blocks.is_empty();
                self.flow.is_after_heading = true;
            }
            "proof" => {
                let title = match self.optional() {
                    Some(own) => own,
                    None => vec![Token::command("proofname", self.place)],
                };
                self.end_paragraph();
                self.flow.before = self.flow.before.max(twips(6.0));
                self.flow.is_tight = true;
                self.open("");
                self.scope.look.italic = Some(true);
                for piece in self.inline(title) {
                    self.piece(piece);
                }
                self.write(". ");
                self.close();
            }
            "appendices" => self.appendix(),
            _ => return false,
        }
        true
    }

    pub(crate) fn end_structure(&mut self, name: &str) -> bool {
        match name {
            "abstract" => {
                self.end_paragraph();
                self.flow.before = self.flow.before.max(twips(14.0));
            }
            "titlepage" => {
                self.end_paragraph();
                self.flow.has_page_break = true;
            }
            "proof" => {
                self.flow.unspace();
                self.write("\u{2003}□");
                self.end_paragraph();
                self.flow.before = self.flow.before.max(twips(6.0));
            }
            "appendices" => {}
            _ => return false,
        }
        true
    }

    fn new_theorem(&mut self) {
        let is_plain = self.star();
        let name: Rc<str> = self.name().into();
        let shared = self.optional().map(|own| self.flat(&own));
        let title = self.required().into();
        let within = self.optional().map(|own| self.flat(&own));
        let counter: Option<Rc<str>> = match (is_plain, shared) {
            (true, _) => None,
            (_, Some(shared)) => Some(shared.into()),
            (_, None) => {
                self.add_counter(name.clone(), None);
                if let Some(within) = &within {
                    self.tie(&name, within, "numberwithin", None);
                }
                Some(name.clone())
            }
        };
        let is_upright = self.flags.get("theorem@upright").copied();
        let theorem = Theorem {
            title,
            counter,
            is_italic: !is_upright.unwrap_or(false),
        };
        self.define_environment(name, Rc::new(Definition::Theorem(theorem)));
    }

    pub(crate) fn begin_theorem(&mut self, theorem: &Theorem) {
        let note = self.optional();
        self.settle_item();
        self.end_paragraph();
        self.flow.before = self.flow.before.max(twips(8.0));
        self.flow.is_tight = true;
        let mut number = String::new();
        if let Some(counter) = &theorem.counter {
            self.step(counter);
            self.mark(counter);
            number = format!("\u{A0}{}", self.shown(counter));
            let title = self.flat(&theorem.title);
            self.labels.name_kind(&self.scope.name, title);
            if let Some((_, kind)) = &mut self.scope.mark {
                *kind = self.scope.name.clone();
            }
        }
        self.open("");
        self.scope.look.bold = Some(true);
        for piece in self.inline(theorem.title.to_vec()) {
            self.piece(piece);
        }
        self.write(&number);
        self.scope.look.bold = None;
        if let Some(note) = note {
            self.write(" (");
            for piece in self.inline(note) {
                self.piece(piece);
            }
            self.write(")");
        }
        self.scope.look.bold = Some(true);
        self.write(".");
        self.close();
        self.write(" ");
        if theorem.is_italic {
            self.scope.look.italic = Some(true);
        }
    }

    pub(crate) fn end_theorem(&mut self) {
        self.end_paragraph();
        self.flow.before = self.flow.before.max(twips(8.0));
    }
}
