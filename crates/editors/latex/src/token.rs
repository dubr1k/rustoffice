//! Знаки исходника. Деление одно на всю программу: по нему строятся цвета,
//! структура и страницы.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// `\name`. Пробелы после имени идут отдельным знаком.
    Command,
    /// Обратная черта и один знак: `\%`, `\\`, `\[`.
    Symbol,
    Open,
    Close,
    /// `[` и `]`. В обычном тексте это простые скобки.
    OpenBracket,
    CloseBracket,
    /// `$` или `$$`.
    Dollar,
    DoubleDollar,
    Ampersand,
    Sub,
    Sup,
    /// Неразрывный пробел `~`.
    Tie,
    Star,
    /// `#1` в определении команды.
    Parameter,
    /// От `%` до конца строки.
    Comment,
    Blank,
    /// Пустая строка.
    Paragraph,
    Text,
    /// Текст, в котором команд нет: `\verb`, `verbatim`, адреса ссылок.
    Verbatim,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    /// Место в исходнике, в байтах.
    pub range: Range<usize>,
}

/// Окружения, содержимое которых печатается или пропускается как есть.
const VERBATIM: [&str; 10] = [
    "verbatim",
    "verbatim*",
    "Verbatim",
    "BVerbatim",
    "LVerbatim",
    "lstlisting",
    "minted",
    "comment",
    "filecontents",
    "filecontents*",
];

/// Команды, у которых первый аргумент — адрес.
const ADDRESSES: [&str; 5] = ["url", "path", "nolinkurl", "href", "lstinline"];

/// Делит исходник на знаки. В файлах стилей `@` — буква в именах команд.
pub(crate) fn tokens(text: &str, is_package: bool) -> Vec<Token> {
    let mut lexer = Lexer {
        text,
        at: 0,
        has_letter_at: is_package,
        output: Vec::new(),
    };
    while lexer.step() {}
    lexer.output
}

struct Lexer<'a> {
    text: &'a str,
    at: usize,
    has_letter_at: bool,
    output: Vec<Token>,
}

impl Lexer<'_> {
    fn push(&mut self, kind: TokenKind, length: usize) {
        let end = (self.at + length).min(self.text.len());
        self.output.push(Token {
            kind,
            range: self.at..end,
        });
        self.at = end;
    }

    /// Длина начала строки из знаков, которые подходят.
    fn run(&self, from: usize, fits: impl Fn(char) -> bool) -> usize {
        let rest = &self.text[from..];
        rest.find(|symbol| !fits(symbol)).unwrap_or(rest.len())
    }

    fn step(&mut self) -> bool {
        let rest = &self.text[self.at..];
        let Some(symbol) = rest.chars().next() else {
            return false;
        };
        match symbol {
            '\\' => self.command(),
            '{' => self.push(TokenKind::Open, 1),
            '}' => self.push(TokenKind::Close, 1),
            '[' => self.push(TokenKind::OpenBracket, 1),
            ']' => self.push(TokenKind::CloseBracket, 1),
            '$' if rest.starts_with("$$") => self.push(TokenKind::DoubleDollar, 2),
            '$' => self.push(TokenKind::Dollar, 1),
            '&' => self.push(TokenKind::Ampersand, 1),
            '_' => self.push(TokenKind::Sub, 1),
            '^' => self.push(TokenKind::Sup, 1),
            '~' => self.push(TokenKind::Tie, 1),
            '*' => self.push(TokenKind::Star, 1),
            '#' => {
                let digits = self.run(self.at + 1, |one| one == '#' || one.is_ascii_digit());
                self.push(TokenKind::Parameter, 1 + digits);
            }
            '%' => {
                let length = rest.find('\n').unwrap_or(rest.len());
                self.push(TokenKind::Comment, length);
            }
            symbol if is_blank(symbol) => {
                let length = self.run(self.at, is_blank);
                let lines = rest[..length].matches('\n').count();
                let kind = if lines > 1 {
                    TokenKind::Paragraph
                } else {
                    TokenKind::Blank
                };
                self.push(kind, length);
            }
            _ => {
                let length = self.run(self.at, |one| !is_blank(one) && !is_special(one));
                self.push(TokenKind::Text, length);
            }
        }
        true
    }

    fn command(&mut self) {
        let has_letter_at = self.has_letter_at;
        let is_letter = |one: char| one.is_ascii_alphabetic() || one == '@' && has_letter_at;
        let length = self.run(self.at + 1, is_letter);
        if length == 0 {
            // `\` в конце строки — это пробел, перевод строки остаётся на месте.
            let next = self.text[self.at + 1..].chars().next();
            let next = next.filter(|next| !matches!(next, '\n' | '\r'));
            return self.push(TokenKind::Symbol, 1 + next.map_or(0, char::len_utf8));
        }
        let text = self.text;
        let name = &text[self.at + 1..self.at + 1 + length];
        self.push(TokenKind::Command, 1 + length);
        match name {
            "makeatletter" => self.has_letter_at = true,
            "makeatother" => self.has_letter_at = false,
            "verb" => {
                if text[self.at..].starts_with('*') {
                    self.push(TokenKind::Star, 1);
                }
                self.quoted();
            }
            "begin" => self.environment(),
            name if ADDRESSES.contains(&name) => self.address(name == "lstinline"),
            _ => {}
        }
    }

    /// Текст между двумя одинаковыми знаками в пределах строки: `|код|`.
    fn quoted(&mut self) {
        let rest = &self.text[self.at..];
        let mark = rest.chars().next().filter(|mark| !is_blank(*mark));
        let Some(mark) = mark else {
            return;
        };
        let line = rest.split('\n').next().unwrap_or_default();
        let inner = &line[mark.len_utf8()..];
        let Some(length) = inner.find(mark) else {
            return;
        };
        self.at += mark.len_utf8();
        self.push(TokenKind::Verbatim, length);
        self.at += mark.len_utf8();
    }

    fn address(&mut self, is_code: bool) {
        let rest = &self.text[self.at..];
        if is_code && rest.starts_with('[') {
            // Настройки языка к самому коду не относятся.
            let Some(length) = rest.find(']') else {
                return;
            };
            self.at += length + 1;
        }
        let blank = self.run(self.at, |one| is_blank(one) && one != '\n');
        let rest = &self.text[self.at + blank..];
        if !rest.starts_with('{') {
            if is_code {
                self.quoted();
            }
            return;
        }
        if blank > 0 {
            self.push(TokenKind::Blank, blank);
        }
        let mut depth = 0_usize;
        let mut length = None;
        for (at, symbol) in rest.char_indices() {
            match symbol {
                '{' => depth += 1,
                '}' if depth == 1 => {
                    length = Some(at - 1);
                    break;
                }
                '}' => depth -= 1,
                '\n' => break,
                _ => {}
            }
        }
        let Some(length) = length else {
            return;
        };
        self.push(TokenKind::Open, 1);
        self.push(TokenKind::Verbatim, length);
        self.push(TokenKind::Close, 1);
    }

    /// Имя после `\begin`, а за ним содержимое окружения без команд.
    fn environment(&mut self) {
        let rest = &self.text[self.at..];
        let Some(inner) = rest.strip_prefix('{') else {
            return;
        };
        let found = VERBATIM.iter().find(|name| {
            let rest = inner.strip_prefix(**name);
            rest.is_some_and(|rest| rest.starts_with('}'))
        });
        let Some(name) = found else {
            return;
        };
        self.push(TokenKind::Open, 1);
        self.push(TokenKind::Text, name.len());
        self.push(TokenKind::Close, 1);
        let body = &self.text[self.at..];
        let end = body.find(&format!("\\end{{{name}}}"));
        self.push(TokenKind::Verbatim, end.unwrap_or(body.len()));
    }
}

fn is_blank(symbol: char) -> bool {
    matches!(symbol, ' ' | '\t' | '\n' | '\r')
}

fn is_special(symbol: char) -> bool {
    matches!(
        symbol,
        '\\' | '{' | '}' | '[' | ']' | '$' | '&' | '_' | '^' | '~' | '*' | '#' | '%'
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(TokenKind, &str)> {
        let tokens = tokens(text, false).into_iter();
        tokens
            .map(|token| (token.kind, &text[token.range]))
            .collect()
    }

    #[test]
    fn commands_inside_code_are_text() {
        use TokenKind::*;
        let found = kinds("\\verb|\\x{|a \\begin{verbatim}\n\\y%\n\\end{verbatim}");
        assert_eq!(found[1], (Verbatim, "\\x{"));
        assert!(found.contains(&(Verbatim, "\n\\y%\n")));
        assert_eq!(kinds("\\url{a%b_c}")[2], (Verbatim, "a%b_c"));
    }

    #[test]
    fn broken_text_does_not_stop_the_reader() {
        for text in [
            "\\",
            "\\\n",
            "\\verb",
            "\\verb|a",
            "\\url{",
            "\\begin{verbatim}",
            "#",
            "я\\ж",
        ] {
            let last = tokens(text, false).pop().unwrap();
            assert!(last.range.end <= text.len());
        }
    }
}
