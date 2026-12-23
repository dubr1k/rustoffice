//! Метки, ссылки и сноски.

use std::collections::HashMap;

use ro_manuscript::{Note, NoteKind, Piece, TextLook};

use crate::NoticeKind;
use crate::cite::{Mark, Sources, Style};
use crate::engine::Engine;
use crate::token::{Token, source, trim};

/// То, на что указывает метка.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Label {
    pub number: String,
    /// Счётчик или окружение теоремы: от него зависит слово перед номером.
    pub kind: String,
    /// Последний заголовок перед меткой.
    pub title: String,
}

/// Метки, найденные при прошлой сборке: ссылка бывает раньше самой метки.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Known {
    labels: HashMap<String, Label>,
    /// Названия теорем по именам окружений.
    kinds: HashMap<String, String>,
    /// Источники из списка литературы.
    pub sources: Sources,
    /// Сокращения: краткая и полная запись.
    pub terms: HashMap<String, (Vec<Token>, Vec<Token>)>,
}

pub(crate) struct Labels<'a> {
    known: &'a Known,
    pub found: Known,
    /// Номера закладок по именам меток.
    numbers: HashMap<String, usize>,
    /// Прошлая сборка не знала метки, на которую есть ссылка.
    pub needs_more: bool,
}

impl<'a> Labels<'a> {
    pub fn new(known: &'a Known) -> Self {
        Self {
            known,
            found: Known::default(),
            numbers: HashMap::new(),
            needs_more: false,
        }
    }

    pub fn name_kind(&mut self, kind: &str, title: String) {
        self.found.kinds.insert(kind.to_owned(), title);
    }

    fn get(&mut self, name: &str) -> Option<Label> {
        let own = self.found.labels.get(name).or(self.known.labels.get(name));
        self.needs_more |= own.is_none();
        own.cloned()
    }

    pub fn source(&mut self, key: &str) -> Option<Mark> {
        let own = self.found.sources.marks.get(key);
        let own = own.or(self.known.sources.marks.get(key));
        self.needs_more |= own.is_none();
        own.cloned()
    }

    /// Сокращение, которое объясняется дальше по тексту.
    pub fn term(&mut self, key: &str) -> Option<(Vec<Token>, Vec<Token>)> {
        let own = self.known.terms.get(key);
        self.needs_more |= own.is_none();
        own.cloned()
    }

    /// Стиль ссылок, с которым закончилась прошлая сборка.
    pub fn known_style(&self) -> Style {
        self.known.sources.style
    }

    /// Закладка Word для метки: в её имени только латинские буквы и цифры.
    pub fn bookmark(&mut self, name: &str) -> String {
        let next = self.numbers.len() + 1;
        let number = self.numbers.entry(name.to_owned()).or_insert(next);
        format!("_Ref{number}")
    }

    /// Устарели ли номера, по которым собран документ.
    pub fn is_stale(&self) -> bool {
        self.needs_more && self.found != *self.known
            || *self.known != Known::default() && self.found != *self.known
    }
}

impl Engine<'_> {
    pub(crate) fn ref_command(&mut self, name: &str) -> bool {
        match name {
            "label" => {
                let own = self.name();
                self.label(&own);
            }
            "ref" | "eqref" | "autoref" | "cref" | "Cref" | "autoref*" | "vref" | "ref*" => {
                self.star();
                let own = self.name();
                self.reference(name, &own);
            }
            "pageref" | "cpageref" | "autopageref" => {
                self.star();
                let own = self.name();
                if name != "pageref" {
                    let word = self.word("pagename").to_lowercase();
                    self.write(&format!("{word}\u{A0}"));
                }
                self.page_reference(&own);
            }
            "nameref" | "Nameref" => {
                self.star();
                let own = self.name();
                if let Some(label) = self.known_label(&own) {
                    self.link(&own, &label.title);
                }
            }
            "hyperref" => {
                let own = self.optional().map(|own| self.flat(&own));
                let text = self.required();
                let inner = self.inline(text);
                match own {
                    Some(own) => {
                        let target = format!("#{}", self.labels.bookmark(&own));
                        self.piece(Piece::Link(target, inner));
                    }
                    None => inner.into_iter().for_each(|piece| self.piece(piece)),
                }
            }
            "url" | "nolinkurl" | "path" => {
                let address = self.address();
                let look = TextLook {
                    font: Some(self.faces.mono.clone()),
                    ..self.scope.look.clone()
                };
                let text = vec![Piece::Text(address.clone(), look)];
                self.address_link(&address, text);
            }
            "href" => {
                self.optional();
                let address = self.address();
                let text = self.required();
                let text = self.inline(text);
                self.address_link(&address, text);
            }
            "footnote" | "endnote" => {
                self.optional();
                let text = self.required();
                self.footnote(text);
            }
            "footnotemark" => {
                self.optional();
                self.notes.push(Note {
                    kind: NoteKind::Footnote,
                    blocks: Vec::new(),
                });
                self.piece(Piece::Note(self.notes.len() - 1, TextLook::default()));
            }
            "footnotetext" => {
                self.optional();
                let text = self.required();
                let note = self.note(text);
                match self.notes.iter_mut().find(|own| own.blocks.is_empty()) {
                    Some(own) => *own = note,
                    None => {
                        self.notes.push(note);
                        self.piece(Piece::Note(self.notes.len() - 1, TextLook::default()));
                    }
                }
            }
            _ => return false,
        }
        true
    }

    /// Адрес печатается как есть: команд в нём нет.
    fn address(&mut self) -> String {
        let tokens = self.required();
        let text = source(trim(&tokens));
        // В аргументе другой команды служебные знаки пишут с чертой.
        let mut output = String::with_capacity(text.len());
        let mut symbols = text.chars().peekable();
        while let Some(symbol) = symbols.next() {
            let is_escape = symbol == '\\'
                && symbols
                    .peek()
                    .is_some_and(|next| "%#&_~{}$".contains(*next));
            if !is_escape {
                output.push(symbol);
            }
        }
        output
    }

    fn address_link(&mut self, address: &str, text: Vec<Piece>) {
        self.piece(Piece::Link(address.to_owned(), text));
    }

    pub(crate) fn label(&mut self, name: &str) {
        if name.is_empty() || !self.in_body {
            return;
        }
        let (number, kind) = match &self.scope.mark {
            Some((number, kind)) => (number.clone(), kind.to_string()),
            None => (String::new(), String::new()),
        };
        let title = self.last_title();
        let own = Label {
            number,
            kind,
            title,
        };
        self.labels.found.labels.insert(name.to_owned(), own);
        self.anchor(name);
    }

    /// Закладка в этом месте. После заголовка она относится к нему самому.
    fn anchor(&mut self, name: &str) {
        let bookmark = self.labels.bookmark(name);
        let marks = [
            Piece::BookmarkStart(bookmark.clone()),
            Piece::BookmarkEnd(bookmark),
        ];
        let is_closed = self.flow.line.is_none() && self.flow.panels.is_empty();
        let is_caption =
            |own: &&mut ro_manuscript::Paragraph| own.style.as_deref() == Some("Caption");
        let is_captioned = is_closed && self.flow.last_paragraph().as_ref().is_some_and(is_caption);
        if (is_captioned || is_closed && self.flow.is_after_heading)
            && let Some(paragraph) = self.flow.last_paragraph()
        {
            paragraph.pieces.extend(marks);
            return;
        }
        match self.flow.line.is_some() {
            true => marks.into_iter().for_each(|mark| self.flow.piece(mark)),
            false => self.flow.marks.extend(marks),
        }
    }

    fn last_title(&self) -> String {
        let mut blocks = self.flow.blocks.iter().rev();
        let found = blocks.find_map(|block| match block {
            ro_manuscript::Block::Paragraph(own) => {
                let style = own.style.as_deref()?;
                let is_heading = style.starts_with("Heading") || style.starts_with("Unnumbered");
                is_heading.then(|| own.text())
            }
            _ => None,
        });
        let title = found.unwrap_or_default();
        // Номер стоит отдельно от названия.
        let title = title.rsplit(['\u{2003}', '\n']).next().unwrap_or_default();
        title.to_owned()
    }

    fn known_label(&mut self, name: &str) -> Option<Label> {
        let label = self.labels.get(name);
        if label.is_none() && self.in_body {
            self.notice(NoticeKind::Label(name.to_owned()));
            self.write("??");
        }
        label
    }

    fn link(&mut self, name: &str, text: &str) {
        let target = format!("#{}", self.labels.bookmark(name));
        let text = vec![Piece::Text(text.to_owned(), self.scope.look.clone())];
        self.piece(Piece::Link(target, text));
    }

    fn reference(&mut self, command: &str, names: &str) {
        for (index, name) in names.split(',').map(str::trim).enumerate() {
            if index > 0 {
                self.write(", ");
            }
            let Some(label) = self.known_label(name) else {
                continue;
            };
            let number = match label.number.is_empty() {
                true => "??",
                false => label.number.as_str(),
            };
            let is_equation = label.kind == "equation";
            let text = match command {
                "ref" | "vref" | "ref*" => number.to_owned(),
                "eqref" => format!("({number})"),
                _ => {
                    let word = self.kind_word(&label.kind, command == "Cref");
                    let number = match is_equation && command != "autoref" {
                        true => format!("({number})"),
                        false => number.to_owned(),
                    };
                    match word.is_empty() || index > 0 {
                        true => number,
                        false => format!("{word}\u{A0}{number}"),
                    }
                }
            };
            self.link(name, &text);
        }
    }

    fn kind_word(&self, kind: &str, is_capital: bool) -> String {
        let known = self.scope.tongue.reference(kind).map(str::to_owned);
        let own = || {
            let found = &self.labels.found.kinds;
            let own = found.get(kind).or(self.labels.known.kinds.get(kind))?;
            Some(own.to_lowercase())
        };
        let word = known.or_else(own).unwrap_or_default();
        let mut symbols = word.chars();
        match symbols.next() {
            Some(first) if is_capital => first.to_uppercase().chain(symbols).collect(),
            _ => word,
        }
    }

    fn page_reference(&mut self, name: &str) {
        if self.known_label(name).is_none() {
            return;
        }
        let bookmark = self.labels.bookmark(name);
        let look = self.scope.look.clone();
        let shown = vec![Piece::Text("0".to_owned(), look)];
        self.piece(Piece::Field(format!("PAGEREF {bookmark} \\h"), shown));
    }

    pub(crate) fn footnote(&mut self, tokens: Vec<Token>) {
        if !self.in_body {
            return;
        }
        let note = self.note(tokens);
        self.notes.push(note);
        self.piece(Piece::Note(self.notes.len() - 1, TextLook::default()));
    }
}
