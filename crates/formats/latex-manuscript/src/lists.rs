//! Списки, выравнивание и цитаты.

use ro_manuscript::{Align, List, Marker, Piece, TextLook};

use crate::count::Digits;
use crate::engine::Engine;
use crate::flow::Item;
use crate::measure::twips;
use crate::token::{Kind, Token, source, trim};

/// Отступы текста пунктов по уровням, в пунктах TeX.
const MARGINS: [f64; 4] = [25.0, 22.0, 19.0, 17.0];
const COUNTERS: [&str; 4] = ["enumi", "enumii", "enumiii", "enumiv"];
const BULLETS: [&str; 4] = ["labelitemi", "labelitemii", "labelitemiii", "labelitemiv"];

/// Имя окружения списка внутри сборщика: по нему `\item` узнаёт свой вид.
const NUMBERED: &str = "enumerate";
const BULLETED: &str = "itemize";
const DESCRIBED: &str = "description";

/// Список, который сейчас набирается.
#[derive(Debug, Clone)]
pub(crate) struct OpenList {
    kind: &'static str,
    /// Номер в списках документа.
    list: Option<usize>,
    level: u8,
    /// Промежуток перед пунктом.
    space: i32,
    hang: i32,
    is_first: bool,
}

impl Engine<'_> {
    pub(crate) fn list_command(&mut self, name: &str) -> bool {
        match name {
            "item" => self.item(),
            "centering" => self.scope.align = Some(Align::Center),
            "raggedright" | "RaggedRight" => self.scope.align = Some(Align::Start),
            "raggedleft" => self.scope.align = Some(Align::End),
            "justifying" => self.scope.align = None,
            "centerline" => {
                let place = self.place;
                let mut tokens = vec![Token::command("begin", place)];
                let name = |tokens: &mut Vec<Token>| {
                    tokens.push(Token::new(Kind::Open, place));
                    tokens.extend(crate::token::plain("center", place));
                    tokens.push(Token::new(Kind::Close, place));
                };
                name(&mut tokens);
                tokens.extend(self.required());
                tokens.push(Token::command("end", place));
                name(&mut tokens);
                self.mouth.push(tokens);
            }
            "setlist" | "setlistdepth" => {
                let kinds = self.optional();
                let options = self.required();
                if kinds.is_none() {
                    let options = self.settings(&options);
                    self.is_compact = options
                        .iter()
                        .any(|(key, _)| matches!(key.as_str(), "nosep" | "noitemsep"));
                }
            }
            _ => return false,
        }
        true
    }

    pub(crate) fn begin_list(&mut self, name: &str) -> bool {
        let kind = match name {
            "enumerate" | "enumerate*" | "compactenum" => NUMBERED,
            "itemize" | "itemize*" | "compactitem" => BULLETED,
            "description" | "compactdesc" | "acronym" => DESCRIBED,
            "list" | "trivlist" => {
                if name == "list" {
                    self.required();
                    self.required();
                }
                BULLETED
            }
            _ => return self.begin_shape(name),
        };
        let mut options = self.optional().unwrap_or_default();
        if name == "acronym" {
            // Самое длинное сокращение: по нему TeX выбирает отступ.
            options.clear();
        }
        if !self.in_body {
            return true;
        }
        self.settle_item();
        self.interrupt();
        self.open_list(kind, &options, name.starts_with("compact"));
        true
    }

    fn open_list(&mut self, kind: &'static str, options: &[Token], is_compact: bool) {
        let depth = self.open_lists.len().min(MARGINS.len() - 1);
        let mut margin = twips(MARGINS[depth]);
        let mut space = twips(match is_compact || self.is_compact {
            true => 0.0,
            false => 4.0,
        });
        let mut label = None;
        let mut start = None;
        let settings = self.settings(options);
        let is_short = settings.len() == 1 && settings[0].1.is_none();
        for (key, value) in settings {
            match (key.as_str(), value) {
                ("nosep" | "noitemsep", _) => space = 0,
                ("itemsep", Some(value)) => space = twips(self.amount(&value)).max(0),
                ("leftmargin", Some(value)) if source(&value) != "*" => {
                    margin = twips(self.amount(&value)).max(0);
                }
                ("label" | "label*", Some(value)) => label = Some(value),
                ("start", Some(value)) => start = Some(self.number(&value)),
                ("resume" | "resume*", _) => start = Some(self.last_number + 1),
                // Прежняя запись пакета `enumerate`: `[a)]`, `[(i)]`.
                (_, None) if is_short && kind == NUMBERED => label = Some(short(options)),
                _ => {}
            }
        }
        let level = match kind {
            NUMBERED => self.scope.numbered,
            _ => self.scope.bulleted,
        };
        let level = level.min(COUNTERS.len() - 1);
        let place = self.place;
        let list = match kind {
            DESCRIBED => None,
            NUMBERED => {
                let counter = COUNTERS[level];
                self.set(counter, start.unwrap_or(1).saturating_sub(1));
                self.scope.numbered += 1;
                let label = label.map(|label| starred(&label, counter));
                let label = label
                    .unwrap_or_else(|| vec![Token::command(&format!("label{counter}"), place)]);
                Some(self.numbered(&label, level))
            }
            _ => {
                self.scope.bulleted += 1;
                let label = label.unwrap_or_else(|| vec![Token::command(BULLETS[level], place)]);
                Some(self.bulleted(&label, level))
            }
        };
        let hang = margin.clamp(0, twips(18.0));
        self.scope.start += margin;
        self.scope.first = Some(0);
        self.scope.align = None;
        if let Some(list) = list
            && let Some(own) = self
                .lists
                .get_mut(list)
                .and_then(|own| own.levels.get_mut(level))
        {
            own.start_indent = self.scope.start;
            own.first_indent = -hang;
        }
        let before = twips(if is_compact { 2.0 } else { 6.0 });
        self.flow.before = self.flow.before.max(before);
        self.open_lists.push(OpenList {
            kind,
            list,
            level: level as u8,
            space,
            hang,
            is_first: true,
        });
    }

    /// Список с номерами: шаблон отметки собирается с местами для номеров.
    fn numbered(&mut self, label: &[Token], level: usize) -> usize {
        self.template = Some(Vec::new());
        let pieces = self.inline(label.to_vec());
        let used = self.template.take().unwrap_or_default();
        let (text, look) = plain_label(&pieces);
        let mut list = List::simple(true);
        for (index, own) in list.levels.iter_mut().enumerate() {
            let kind = used.iter().rev().find(|(level, _)| *level == index);
            if let Some((_, digits)) = kind {
                own.marker = marker(*digits);
            }
        }
        if let Some(own) = list.levels.get_mut(level) {
            own.text = text;
            own.look = look;
            if used.is_empty() {
                own.marker = Marker::None;
            }
        }
        self.lists.push(list);
        self.lists.len() - 1
    }

    fn bulleted(&mut self, label: &[Token], level: usize) -> usize {
        let pieces = self.inline(label.to_vec());
        let (text, look) = plain_label(&pieces);
        let mut list = List::simple(false);
        if let Some(own) = list.levels.get_mut(level)
            && !text.is_empty()
        {
            own.text = text;
            own.look = look;
        }
        self.lists.push(list);
        self.lists.len() - 1
    }

    fn item(&mut self) {
        let label = self.optional();
        if !self.in_body {
            return;
        }
        self.settle_item();
        self.flow.close();
        let Some(own) = self.open_lists.last_mut() else {
            // Пункт вне списка — просто новый абзац.
            return self.end_paragraph();
        };
        let is_first = std::mem::take(&mut own.is_first);
        let own = own.clone();
        self.flow.is_tight = false;
        if !is_first {
            self.flow.before = self.flow.before.max(own.space);
        }
        if own.kind == NUMBERED && label.is_none() {
            let counter = COUNTERS[usize::from(own.level)];
            self.step(counter);
            self.mark(counter);
            self.last_number = self.value(counter);
            if is_first
                && let Some(list) = own.list.and_then(|list| self.lists.get_mut(list))
                && let Some(level) = list.levels.get_mut(usize::from(own.level))
            {
                level.start = u32::try_from(self.last_number).unwrap_or(1);
            }
        }
        let mut item = Item {
            list: own.list.map(|list| (list, own.level)),
            label: Vec::new(),
            hang: own.hang,
        };
        if own.kind == DESCRIBED || label.is_some() {
            item.list = None;
            self.open("");
            if own.kind == DESCRIBED {
                self.scope.look.bold = Some(true);
                item.hang = self.scope.start.min(twips(25.0));
            }
            item.label = self.inline(label.unwrap_or_default());
            self.close();
        }
        self.flow.item = Some(item);
    }

    pub(crate) fn end_list(&mut self, name: &str) -> bool {
        let is_list = matches!(
            name,
            "enumerate"
                | "enumerate*"
                | "compactenum"
                | "itemize"
                | "itemize*"
                | "compactitem"
                | "description"
                | "compactdesc"
                | "acronym"
                | "list"
                | "trivlist"
        );
        if !is_list {
            return self.end_shape(name);
        }
        if self.in_body {
            self.settle_item();
            self.interrupt();
            self.open_lists.pop();
            self.flow.before = self.flow.before.max(twips(6.0));
        }
        true
    }

    /// Окружения, которые меняют только вид абзацев.
    fn begin_shape(&mut self, name: &str) -> bool {
        let side = twips(25.0);
        let scope = &mut self.scope;
        match name {
            "center" => scope.align = Some(Align::Center),
            "flushleft" => scope.align = Some(Align::Start),
            "flushright" => scope.align = Some(Align::End),
            "quote" | "quotation" | "verse" | "displayquote" | "adjustwidth" => {
                scope.start += side;
                scope.end += side;
                scope.is_verse = name == "verse";
                if scope.is_verse {
                    scope.align = Some(Align::Start);
                }
                if name != "quotation" {
                    scope.first = Some(0);
                }
                if name == "adjustwidth" {
                    self.required();
                    self.required();
                }
            }
            _ => return false,
        }
        if self.in_body {
            self.settle_item();
            self.end_paragraph();
            self.flow.before = self.flow.before.max(twips(8.0));
        }
        true
    }

    fn end_shape(&mut self, name: &str) -> bool {
        let is_known = matches!(
            name,
            "center"
                | "flushleft"
                | "flushright"
                | "quote"
                | "quotation"
                | "verse"
                | "displayquote"
                | "adjustwidth"
        );
        if is_known && self.in_body {
            self.interrupt();
            self.flow.before = self.flow.before.max(twips(8.0));
        }
        is_known
    }
}

fn marker(digits: Digits) -> Marker {
    match digits {
        Digits::Arabic | Digits::Sign => Marker::Decimal,
        Digits::LowerRoman => Marker::LowerRoman,
        Digits::UpperRoman => Marker::UpperRoman,
        Digits::LowerLetter => Marker::LowerLetter,
        Digits::UpperLetter => Marker::UpperLetter,
        Digits::LowerRussian => Marker::RussianLower,
        Digits::UpperRussian => Marker::RussianUpper,
    }
}

/// Текст отметки и её оформление. Разного оформления внутри одной отметки в
/// Word не бывает.
fn plain_label(pieces: &[Piece]) -> (String, TextLook) {
    let mut text = String::new();
    let mut look = None;
    for piece in pieces {
        match piece {
            Piece::Text(own, style) => {
                text.push_str(own);
                look.get_or_insert_with(|| style.clone());
            }
            Piece::Equation(equation, _) => text.push_str(&equation.to_string()),
            _ => {}
        }
    }
    (text, look.unwrap_or_default())
}

/// Ставит счётчик на место звёздочки: `\alph*)`.
fn starred(label: &[Token], counter: &str) -> Vec<Token> {
    let mut output = Vec::new();
    let mut is_after_digits = false;
    for token in label {
        if is_after_digits && token.kind == Kind::Char('*') {
            output.push(Token::new(Kind::Open, token.place));
            output.extend(crate::token::plain(counter, token.place));
            output.push(Token::new(Kind::Close, token.place));
        } else {
            output.push(token.clone());
        }
        is_after_digits = token.name().is_some_and(|name| Digits::of(name).is_some());
    }
    output
}

/// Отметка из образца: первая из букв `1`, `a`, `A`, `i`, `I` заменяется
/// номером.
fn short(options: &[Token]) -> Vec<Token> {
    let mut output = Vec::new();
    let mut is_found = false;
    for token in trim(options) {
        let name = match token.kind {
            Kind::Char('1') => "arabic",
            Kind::Char('a') => "alph",
            Kind::Char('A') => "Alph",
            Kind::Char('i') => "roman",
            Kind::Char('I') => "Roman",
            Kind::Char('а') => "asbuk",
            Kind::Char('А') => "Asbuk",
            _ => "",
        };
        if is_found || name.is_empty() {
            output.push(token.clone());
            continue;
        }
        is_found = true;
        output.push(Token::command(name, token.place));
        output.push(Token::new(Kind::Char('*'), token.place));
    }
    output
}
