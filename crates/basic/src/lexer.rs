//! Лексемы. Разбор не останавливается на ошибках: по нему раскрашивается и
//! недописанный код.

use std::ops::Range;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    pub kind: TokenKind,
    /// Место в байтах исходного текста.
    pub range: Range<usize>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TokenKind {
    /// Имя или ключевое слово вместе со знаком типа: `Name$`.
    Word,
    /// Имя в квадратных скобках: `[A1:B2]`.
    Bracketed,
    Number,
    Text,
    /// `#31/12/2026#`
    Date,
    /// `#If`, `#Const` и другие условия сборки.
    Directive,
    Comment,
    /// Знак действия или пунктуации.
    Sign,
    /// Конец строки кода. Перенос через ` _` его не даёт.
    LineEnd,
    /// Знак, которого в языке нет, или незакрытая строка.
    Unknown,
}

/// Слова языка. Имена функций и типов сюда не входят.
const KEYWORDS: [&str; 102] = [
    "access",
    "addressof",
    "alias",
    "and",
    "any",
    "append",
    "as",
    "attribute",
    "base",
    "binary",
    "boolean",
    "byref",
    "byte",
    "byval",
    "call",
    "case",
    "close",
    "compare",
    "const",
    "currency",
    "date",
    "declare",
    "dim",
    "do",
    "double",
    "each",
    "else",
    "elseif",
    "empty",
    "end",
    "endif",
    "enum",
    "eqv",
    "erase",
    "error",
    "event",
    "exit",
    "explicit",
    "false",
    "for",
    "friend",
    "function",
    "get",
    "global",
    "gosub",
    "goto",
    "if",
    "imp",
    "implements",
    "in",
    "integer",
    "is",
    "let",
    "lib",
    "like",
    "long",
    "longlong",
    "longptr",
    "loop",
    "me",
    "mod",
    "module",
    "new",
    "next",
    "not",
    "nothing",
    "null",
    "object",
    "on",
    "option",
    "optional",
    "or",
    "paramarray",
    "preserve",
    "private",
    "property",
    "ptrsafe",
    "public",
    "raiseevent",
    "redim",
    "resume",
    "return",
    "select",
    "set",
    "single",
    "static",
    "step",
    "stop",
    "string",
    "sub",
    "then",
    "to",
    "true",
    "type",
    "typeof",
    "until",
    "variant",
    "wend",
    "while",
    "with",
    "withevents",
    "xor",
];

/// Слово языка в любом регистре.
pub fn is_keyword(word: &str) -> bool {
    let word = word.to_ascii_lowercase();
    KEYWORDS.binary_search(&&*word).is_ok()
}

struct Lexer<'a> {
    text: &'a str,
    at: usize,
    /// Начало оператора: здесь `Rem` — примечание, а `#If` — условие сборки.
    is_start: bool,
    output: Vec<Token>,
}

/// Делит код на лексемы. Пробелы и переносы пропускаются.
pub fn tokens(text: &str) -> Vec<Token> {
    let mut lexer = Lexer {
        text,
        at: 0,
        is_start: true,
        output: Vec::new(),
    };
    while lexer.step() {}
    lexer.output
}

impl Lexer<'_> {
    fn rest(&self) -> &str {
        &self.text[self.at..]
    }

    fn next(&self) -> Option<char> {
        self.rest().chars().next()
    }

    fn push(&mut self, kind: TokenKind, length: usize) {
        let range = self.at..self.at + length;
        self.at = range.end;
        // Метка и двоеточие тоже начинают оператор заново.
        let is_colon = kind == TokenKind::Sign && &self.text[range.clone()] == ":";
        self.is_start = kind == TokenKind::LineEnd || is_colon;
        self.output.push(Token { kind, range });
    }

    fn step(&mut self) -> bool {
        let Some(symbol) = self.next() else {
            return false;
        };
        match symbol {
            '\n' => self.push(TokenKind::LineEnd, 1),
            '\r' => self.at += 1,
            _ if symbol.is_whitespace() => self.space(),
            '\'' => {
                let length = self.comment();
                self.push(TokenKind::Comment, length);
            }
            '"' => self.string(),
            '#' => self.hash(),
            '[' => self.bracket(),
            '&' => self.ampersand(),
            '.' if self.follows(1, |next| next.is_ascii_digit()) => self.number(),
            _ if symbol.is_ascii_digit() => self.number(),
            _ if symbol.is_alphabetic() || symbol == '_' => self.word(),
            _ => self.sign(symbol),
        }
        true
    }

    fn follows(&self, skip: usize, check: impl Fn(char) -> bool) -> bool {
        self.rest().chars().nth(skip).is_some_and(check)
    }

    /// Пробелы. Подчёркивание после них в конце строки склеивает её со
    /// следующей.
    fn space(&mut self) {
        let rest = self.rest();
        let body = rest.trim_start_matches(|c: char| c.is_whitespace() && c != '\n');
        self.at += rest.len() - body.len();
        if let Some(after) = continuation(self.rest()) {
            self.at += after;
        }
    }

    /// Длина примечания. Перенос строки продолжает и его.
    fn comment(&self) -> usize {
        let rest = self.rest();
        let mut length = 0;
        loop {
            let line = rest[length..].split('\n').next().unwrap_or_default();
            length += line.len();
            let line = line.trim_end();
            if !line.ends_with(" _") || length >= rest.len() {
                break;
            }
            length += 1;
        }
        rest[..length].trim_end().len()
    }

    fn string(&mut self) {
        let rest = self.rest();
        let mut at = 1;
        loop {
            let Some(found) = rest[at..].find(['"', '\n']) else {
                let length = rest.len();
                return self.push(TokenKind::Unknown, length);
            };
            at += found;
            if rest[at..].starts_with('\n') {
                return self.push(TokenKind::Unknown, at);
            }
            // Две кавычки подряд — кавычка внутри текста.
            if !rest[at..].starts_with("\"\"") {
                return self.push(TokenKind::Text, at + 1);
            }
            at += 2;
        }
    }

    /// Дата, условие сборки или номер файла.
    fn hash(&mut self) {
        let rest = self.rest();
        let line = rest.split('\n').next().unwrap_or_default();
        if self.is_start {
            let word = line[1..].trim_start();
            let word = word.split(|c: char| !c.is_alphabetic()).next();
            let word = word.unwrap_or_default().to_ascii_lowercase();
            if ["if", "elseif", "else", "end", "const"].contains(&&*word) {
                let start = line.len() - line[1..].trim_start().len();
                return self.push(TokenKind::Directive, start + word.len());
            }
        }
        let date = line[1..].find('#').map(|end| &line[1..=end]);
        if let Some(date) = date.filter(|date| is_date(date)) {
            let length = date.len() + 2;
            return self.push(TokenKind::Date, length);
        }
        self.push(TokenKind::Sign, 1);
    }

    fn bracket(&mut self) {
        let rest = self.rest();
        let end = rest.find([']', '\n']);
        match end.filter(|end| rest[*end..].starts_with(']')) {
            Some(end) => self.push(TokenKind::Bracketed, end + 1),
            None => self.push(TokenKind::Unknown, 1),
        }
    }

    /// Сцепление строк или число в другой системе счисления.
    fn ampersand(&mut self) {
        let rest = self.rest();
        let mark = rest[1..].chars().next().unwrap_or_default();
        let radix = match mark {
            'h' | 'H' => 16,
            'o' | 'O' => 8,
            _ => return self.push(TokenKind::Sign, 1),
        };
        let digits = rest[2..].chars().take_while(|own| own.is_digit(radix));
        let count = digits.count();
        if count == 0 {
            return self.push(TokenKind::Sign, 1);
        }
        let length = 2 + count;
        let length = length + suffix(&rest[length..], "%&^");
        self.push(TokenKind::Number, length);
    }

    fn number(&mut self) {
        let rest = self.rest();
        let digits = |at: usize| {
            let own = rest[at..].bytes().take_while(u8::is_ascii_digit);
            at + own.count()
        };
        let mut at = digits(0);
        if rest[at..].starts_with('.') {
            at = digits(at + 1);
        }
        if rest[at..].starts_with(['e', 'E', 'd', 'D']) {
            let sign = usize::from(rest[at + 1..].starts_with(['+', '-']));
            let end = digits(at + 1 + sign);
            if end > at + 1 + sign {
                at = end;
            }
        }
        at += suffix(&rest[at..], "%&!#@^");
        self.push(TokenKind::Number, at);
    }

    fn word(&mut self) {
        let rest = self.rest();
        let end = rest.find(|c: char| !c.is_alphanumeric() && c != '_');
        let end = end.unwrap_or(rest.len());
        if self.is_start && rest[..end].eq_ignore_ascii_case("rem") {
            let length = self.comment();
            return self.push(TokenKind::Comment, length);
        }
        let end = end + suffix(&rest[end..], "%&!#@$^");
        self.push(TokenKind::Word, end);
    }

    fn sign(&mut self, symbol: char) {
        const PAIRS: [&str; 4] = ["<>", "<=", ">=", ":="];
        if PAIRS.iter().any(|pair| self.rest().starts_with(pair)) {
            return self.push(TokenKind::Sign, 2);
        }
        let kind = match "+-*/\\^=<>(),.;:!@$%?{}".contains(symbol) {
            true => TokenKind::Sign,
            false => TokenKind::Unknown,
        };
        self.push(kind, symbol.len_utf8());
    }
}

/// Длина переноса строки в начале: подчёркивание, пробелы и конец строки.
fn continuation(rest: &str) -> Option<usize> {
    let after = rest.strip_prefix('_')?;
    let line = after.split('\n').next()?;
    let has_end = line.len() < after.len();
    (has_end && line.trim().is_empty()).then_some(line.len() + 2)
}

/// Знак типа сразу за именем или числом. Перед именем, числом и кавычкой это
/// уже знак действия: `a&b`, `a!b`.
fn suffix(rest: &str, allowed: &str) -> usize {
    let mut symbols = rest.chars();
    let Some(mark) = symbols.next().filter(|own| allowed.contains(*own)) else {
        return 0;
    };
    let next = symbols.next().unwrap_or(' ');
    let is_name = next.is_alphanumeric() || next == '_';
    let is_operator = match mark {
        '&' | '^' => is_name || "\"([.".contains(next),
        '!' => is_name || next == '[',
        _ => is_name,
    };
    usize::from(!is_operator)
}

/// Между решётками дата или время, а не конец одного номера файла и начало
/// другого.
fn is_date(text: &str) -> bool {
    let is_known = |c: char| c.is_alphanumeric() || " /-:,.".contains(c);
    let has_digit = text.contains(|c: char| c.is_ascii_digit());
    let has_parts = text.contains(['/', '-', ':']) || text.contains(char::is_alphabetic);
    has_digit && has_parts && text.chars().all(is_known)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<(&str, TokenKind)> {
        let tokens = tokens(text);
        let own = tokens.iter();
        own.map(|token| (&text[token.range.clone()], token.kind))
            .collect()
    }

    #[test]
    fn keywords_are_sorted() {
        assert!(KEYWORDS.is_sorted());
        assert!(is_keyword("Sub") && is_keyword("While") && !is_keyword("MsgBox"));
    }

    #[test]
    fn marks_of_types_differ_from_operators() {
        use TokenKind::{Number, Sign, Text, Word};
        assert_eq!(
            kinds("a$=b&\"x\"&c%+1.5E+3#"),
            [
                ("a$", Word),
                ("=", Sign),
                ("b", Word),
                ("&", Sign),
                ("\"x\"", Text),
                ("&", Sign),
                ("c%", Word),
                ("+", Sign),
                ("1.5E+3#", Number),
            ]
        );
        assert_eq!(kinds("Left$(s)")[0], ("Left$", Word));
        assert_eq!(kinds("&HFF& ")[0], ("&HFF&", Number));
    }

    #[test]
    fn hashes_are_dates_files_and_directives() {
        use TokenKind::{Date, Directive, Sign};
        assert_eq!(kinds("x = #1/2/2026#")[2], ("#1/2/2026#", Date));
        assert_eq!(kinds("Print #1, #2")[1], ("#", Sign));
        assert_eq!(kinds("#If VBA7 Then")[0], ("#If", Directive));
    }

    #[test]
    fn lines_continue_and_comments_end() {
        use TokenKind::{Comment, LineEnd};
        let text = "a = _\n 1 ' и _\n всё\nRem так\n";
        let found = kinds(text);
        let ends = found.iter().filter(|(_, kind)| *kind == LineEnd);
        assert_eq!(ends.count(), 2);
        assert_eq!(found[3], ("' и _\n всё", Comment));
        assert_eq!(found[5], ("Rem так", Comment));
    }
}
