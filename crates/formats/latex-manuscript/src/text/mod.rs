//! Обычный текст: буквы, кавычки, тире, пробелы и код без разбора.

mod accents;

use ro_manuscript::{Block, Paragraph, ParagraphLook, TextLook};

use crate::engine::Engine;
use crate::token::{Kind, source};
use crate::words::Tongue;

impl Engine<'_> {
    pub(crate) fn character(&mut self, symbol: char) {
        if !self.in_body {
            return;
        }
        let text = match symbol {
            '-' => ["-", "–", "—"][self.repeats('-', 2)],
            '`' => ["‘", "“"][self.repeats('`', 1)],
            '\'' => ["’", "”"][self.repeats('\'', 1)],
            '<' => ["<", "«"][self.repeats('<', 1)],
            '>' => [">", "»"][self.repeats('>', 1)],
            ',' => [",", "„"][self.repeats(',', 1)],
            '"' => return self.shorthand(),
            '\u{A0}' => {
                self.flow.unspace();
                "\u{A0}"
            }
            symbol => {
                let mut buffer = [0; 4];
                return self.write(symbol.encode_utf8(&mut buffer));
            }
        };
        // В моноширинном тексте знаки остаются собой.
        let is_code = self.scope.look.font.as_deref() == Some(self.faces.mono.as_str());
        if is_code && !matches!(symbol, '\u{A0}') {
            let count = match text {
                "—" => 3,
                "–" | "“" | "”" | "«" | "»" | "„" => 2,
                _ => 1,
            };
            let own = symbol.to_string().repeat(count);
            return self.write(&own);
        }
        self.write(text);
    }

    /// Сколько таких же знаков идёт следом, не больше предела.
    fn repeats(&mut self, symbol: char, most: usize) -> usize {
        let mut count = 0;
        while count < most && self.sign(symbol) {
            count += 1;
        }
        count
    }

    /// Сочетания `babel` с прямой кавычкой: `"<`, `"---`, `"=`.
    fn shorthand(&mut self) {
        if matches!(
            self.scope.tongue,
            Tongue::English | Tongue::French | Tongue::Spanish
        ) {
            return self.write("\"");
        }
        let Some(token) = self.next() else {
            return self.write("\"");
        };
        let text = match token.kind {
            Kind::Char('<') => "«",
            Kind::Char('>') => "»",
            Kind::Char('`') => "„",
            Kind::Char('\'') => "“",
            Kind::Char('=') => "-",
            Kind::Char('\u{A0}') => "\u{2011}",
            Kind::Char('|' | '"') => return,
            Kind::Char(',') => "\u{202F}",
            Kind::Char('-') => {
                let count = self.repeats('-', 2);
                if count < 2 {
                    // Возможный перенос.
                    let rest = "-".repeat(count);
                    return self.write(&format!("\u{AD}{rest}"));
                }
                if self.sign('*') {
                    // Тире в начале прямой речи.
                    return self.write("—\u{A0}");
                }
                if self.sign('\u{A0}') {
                    return self.write("—");
                }
                // Тире не переходит на новую строку.
                if self.flow.has_text() {
                    self.flow.unspace();
                    return self.write("\u{A0}—");
                }
                return self.write("—");
            }
            Kind::Char(letter) if letter.is_alphabetic() && self.scope.tongue == Tongue::German => {
                let own = match letter {
                    'a' => "ä",
                    'o' => "ö",
                    'u' => "ü",
                    'A' => "Ä",
                    'O' => "Ö",
                    'U' => "Ü",
                    's' => "ß",
                    _ => "",
                };
                if own.is_empty() {
                    self.write("\"");
                    self.mouth.back(token);
                }
                return self.write(own);
            }
            _ => {
                self.mouth.back(token);
                "\""
            }
        };
        self.write(text);
    }

    pub(crate) fn text_command(&mut self, name: &str) -> bool {
        // У части имён есть и другой смысл: `\d{x}` ставит точку под буквой.
        if let Some(mark) = accents::mark(name) {
            let base = self.required();
            let base = self.flat(&base);
            let text = match base.is_empty() {
                // `\^{}` и `\~{}` печатают сам знак.
                true => match name {
                    "^" | "~" | "`" | "'" | "\"" => name.to_owned(),
                    _ => String::new(),
                },
                false => accents::accented(&base, mark),
            };
            self.write(&text);
            return true;
        }
        let known = ro_latex::letter(name);
        if !known.is_empty() {
            self.write(known);
            return true;
        }
        let text = match name {
            "%" | "$" | "&" | "#" | "_" | "{" | "}" => name,
            " " | "space" | "nobreakspace" => {
                if name == "nobreakspace" {
                    self.write("\u{A0}");
                } else if self.in_body && self.flow.has_text() {
                    self.flow.text(" ", &self.scope.look);
                }
                return true;
            }
            "," | "thinspace" => "\u{202F}",
            ":" | ";" | ">" | "enspace" | "enskip" => "\u{2002}",
            "quad" => "\u{2003}",
            "qquad" => "\u{2003}\u{2003}",
            "-" => "\u{AD}",
            "/" | "@" | "!" | "|" | "null" | "strut" | "relax" | "protect" | "ignorespaces"
            | "leavevmode" | "noexpand" => return true,
            "textunderscore" => "_",
            "textdollar" => "$",
            "textquotesingle" => "'",
            "textquotedbl" => "\"",
            "textperthousand" | "permil" => "‰",
            "textasteriskcentered" => "∗",
            "textdagger" | "dag" => "†",
            "textdaggerdbl" | "ddag" => "‡",
            "textperiodcentered" => "·",
            "textordfeminine" => "ª",
            "textordmasculine" => "º",
            "textonehalf" => "½",
            "textrightarrow" => "→",
            "textleftarrow" => "←",
            "textmu" | "micro" => "µ",
            "textpm" => "±",
            "texttimes" => "×",
            "cyrdash" => "—",
            "guilsinglleft" => "‹",
            "guilsinglright" => "›",
            "XeTeX" | "BibTeX" | "LuaTeX" | "pdfTeX" | "AmS" | "LuaLaTeX" | "XeLaTeX"
            | "pdfLaTeX" => name,
            "LaTeXe" => "LaTeX2ε",
            "unskip" => {
                self.flow.unspace();
                return true;
            }
            "xspace" => {
                let next = self.mouth.peek().map(|token| token.kind);
                let needs = match next {
                    Some(Kind::Char(symbol)) => !".,;:!?)'-/\u{A0}]»”’".contains(symbol),
                    Some(Kind::Command(name)) => {
                        !matches!(&*name, " " | "/" | "footnote" | "xspace")
                    }
                    Some(Kind::Open | Kind::Math) => true,
                    _ => false,
                };
                if needs && self.in_body {
                    self.flow.space(&self.scope.look);
                }
                return true;
            }
            "today" => {
                let today = self.scope.tongue.date(self.options.today);
                self.write(&today);
                return true;
            }
            "verb" | "lstinline" | "mintinline" => {
                self.verb(name);
                return true;
            }
            "text" | "mbox" | "hbox" | "vbox" | "makebox" | "framebox" | "fbox" | "raisebox"
            | "parbox" | "textls*" | "resizebox" | "scalebox" | "rotatebox" | "texorpdfstring" => {
                self.boxed(name);
                return true;
            }
            "enquote" => {
                self.star();
                let place = self.place;
                let (open, close) = self.scope.tongue.quotes();
                let mut tokens = crate::token::plain(open, place);
                tokens.extend(self.required());
                tokens.extend(crate::token::plain(close, place));
                self.mouth.push(tokens);
                return true;
            }
            _ => return self.word_command(name),
        };
        self.write(text);
        true
    }

    /// Слова, которые зависят от языка: `\contentsname`, `\figurename`.
    fn word_command(&mut self, name: &str) -> bool {
        match self.scope.tongue.word(name) {
            Some(word) => self.write(word),
            None => return false,
        }
        true
    }

    /// Рамки и коробки: остаётся содержимое.
    fn boxed(&mut self, name: &str) {
        match name {
            "makebox" | "framebox" | "parbox" => {
                self.optional();
                self.optional();
                if name == "parbox" {
                    self.optional();
                    self.required();
                }
            }
            "raisebox" => {
                self.required();
                self.optional();
                self.optional();
            }
            "resizebox" => {
                self.star();
                self.required();
                self.required();
            }
            "scalebox" => {
                self.required();
                self.optional();
            }
            "rotatebox" => {
                self.optional();
                self.required();
            }
            "hbox" | "vbox" => {
                // `\hbox to 3cm{…}`: ширину задаёт сама строка.
                let mut rest = Vec::new();
                while let Some(token) = self.next() {
                    let is_size = matches!(token.kind, Kind::Char(_) | Kind::Space)
                        || token.name().is_some_and(|own| self.length(own).is_some());
                    let is_open = token.kind == Kind::Open;
                    self.mouth.back(token.clone());
                    if is_open || !is_size {
                        break;
                    }
                    self.next();
                    rest.push(token);
                }
            }
            _ => {}
        }
        let place = self.place;
        let mut tokens = vec![crate::token::Token::new(Kind::Open, place)];
        tokens.extend(self.required());
        tokens.push(crate::token::Token::new(Kind::Close, place));
        if name == "texorpdfstring" {
            self.required();
        }
        self.mouth.push(tokens);
    }

    fn verb(&mut self, name: &str) {
        if name != "verb" {
            self.optional();
        }
        if name == "mintinline" {
            self.required();
        }
        let text = match self.mouth.symbol() {
            Some('*') if name == "verb" => self.mouth.symbol().and_then(|mark| self.quoted(mark)),
            Some('{') if name != "verb" => {
                let tokens = self.group();
                Some(source(&tokens))
            }
            Some(mark) => self.quoted(mark),
            None => None,
        };
        let look = self.code_look();
        let look = std::mem::replace(&mut self.scope.look, look);
        self.write(&text.unwrap_or_default());
        self.scope.look = look;
    }

    fn quoted(&mut self, mark: char) -> Option<String> {
        self.mouth.raw(mark.encode_utf8(&mut [0; 4]))
    }

    fn code_look(&self) -> TextLook {
        TextLook {
            font: Some(self.faces.mono.clone()),
            ..self.scope.look.clone()
        }
    }

    /// Окружения, в которых команд нет.
    pub(crate) fn begin_verbatim(&mut self, name: &str) -> bool {
        let is_shown = match name {
            "verbatim" | "verbatim*" | "Verbatim" | "BVerbatim" | "LVerbatim" | "lstlisting"
            | "minted" | "alltt" => true,
            "comment" | "filecontents" | "filecontents*" => false,
            _ => return false,
        };
        // Настройки стоят в той же строке, что и начало.
        let options = match name {
            "Verbatim" | "BVerbatim" | "LVerbatim" | "lstlisting" | "minted" => self.optional(),
            _ => None,
        };
        if name == "minted" {
            self.required();
        }
        let mark = format!("\\end{{{name}}}");
        let text = self.mouth.raw(&mark).unwrap_or_default();
        if is_shown && self.in_body {
            self.listing(&text, options.as_deref());
        }
        self.close();
        true
    }

    /// Код вместе с подписью из настроек `caption` и `label`.
    pub(crate) fn listing(&mut self, text: &str, options: Option<&[crate::token::Token]>) {
        let (mut caption, mut title, mut label) = (None, None, None);
        for (key, value) in self.settings(options.unwrap_or_default()) {
            match key.as_str() {
                "caption" => caption = value,
                "title" => title = value,
                "label" => label = value.map(|own| source(&own)),
                _ => {}
            }
        }
        let is_plain = caption.is_none();
        if let Some(own) = caption.or(title) {
            // Краткая подпись для списка стоит в квадратных скобках.
            let own = match own.iter().position(|own| own.kind == Kind::Char(']')) {
                Some(end) if own.first().is_some_and(|own| own.kind == Kind::Char('[')) => {
                    own[end + 1..].to_vec()
                }
                _ => own,
            };
            self.caption(Some("lstlisting"), is_plain, own);
        }
        if let Some(label) = label {
            self.label(&label);
        }
        self.code(text);
    }

    /// Код отдельными строками одного абзаца.
    pub(crate) fn code(&mut self, text: &str) {
        // Остаток строки с началом окружения и последний перевод строки к коду
        // не относятся.
        let text = match text.split_once('\n') {
            Some((first, rest)) if first.trim().is_empty() => rest,
            _ => text,
        };
        let text = text.trim_end_matches([' ', '\t']);
        let text = text.strip_suffix('\n').unwrap_or(text);
        let text = text.replace('\r', "").replace('\t', "    ");
        let space = crate::measure::twips(6.0);
        self.flow.close();
        self.flow.is_tight = true;
        let mut paragraph = Paragraph {
            style: Some("HTMLPreformatted".to_owned()),
            look: ParagraphLook {
                before: Some(space),
                after: Some(space),
                start: (self.scope.start != 0).then_some(self.scope.start),
                ..ParagraphLook::default()
            },
            origin: self.origin(),
            ..Paragraph::default()
        };
        let look = TextLook {
            half_points: self.scope.look.half_points,
            ..TextLook::default()
        };
        paragraph.push(&text, &look);
        self.block(Block::Paragraph(paragraph));
        self.interrupt();
    }
}
