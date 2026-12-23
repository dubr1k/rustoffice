//! Знаки, из которых складывается документ во время сборки.

use std::rc::Rc;

/// Место в исходнике.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Place {
    /// Номер в [`crate::Composed::files`].
    pub file: u32,
    /// Байт от начала файла.
    pub at: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Kind {
    /// Имя без обратной черты.
    Command(Rc<str>),
    Char(char),
    Space,
    /// Пустая строка.
    Par,
    Open,
    Close,
    /// `$`
    Math,
    /// `&`
    Cell,
    Sup,
    Sub,
    Hash,
    /// `#1` в теле команды.
    Parameter(u8),
    /// Конец окружения, заданного в документе: сначала читается его тело.
    Leave,
    /// Конец отдельно собираемой части.
    Stop,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Token {
    pub kind: Kind,
    pub place: Place,
}

impl Token {
    pub fn new(kind: Kind, place: Place) -> Self {
        Self { kind, place }
    }

    pub fn command(name: &str, place: Place) -> Self {
        Self::new(Kind::Command(name.into()), place)
    }

    pub fn is_command(&self, name: &str) -> bool {
        matches!(&self.kind, Kind::Command(own) if &**own == name)
    }

    pub fn name(&self) -> Option<&Rc<str>> {
        match &self.kind {
            Kind::Command(name) => Some(name),
            _ => None,
        }
    }
}

/// Знаки готовой строки: обычный текст без команд.
pub(crate) fn plain(text: &str, place: Place) -> Vec<Token> {
    let kind = |symbol| match symbol {
        ' ' => Kind::Space,
        symbol => Kind::Char(symbol),
    };
    let tokens = text.chars().map(|symbol| Token::new(kind(symbol), place));
    tokens.collect()
}

/// Возвращает знакам вид исходника.
pub(crate) fn source(tokens: &[Token]) -> String {
    let mut output = String::new();
    let mut is_after_word = false;
    for token in tokens {
        let was_word = std::mem::take(&mut is_after_word);
        match &token.kind {
            Kind::Command(name) => {
                output.push('\\');
                output.push_str(name);
                is_after_word = name.ends_with(|last: char| last.is_ascii_alphabetic());
            }
            Kind::Char('\u{A0}') => output.push('~'),
            Kind::Char(symbol) => {
                if was_word && symbol.is_ascii_alphabetic() {
                    output.push(' ');
                }
                output.push(*symbol);
            }
            Kind::Space => output.push(' '),
            Kind::Par => output.push_str("\n\n"),
            Kind::Open => output.push('{'),
            Kind::Close => output.push('}'),
            Kind::Math => output.push('$'),
            Kind::Cell => output.push('&'),
            Kind::Sup => output.push('^'),
            Kind::Sub => output.push('_'),
            Kind::Hash => output.push('#'),
            Kind::Parameter(number) => output.push_str(&format!("#{number}")),
            Kind::Leave | Kind::Stop => {}
        }
    }
    output
}

/// Делит знаки там, где подходит условие, не заглядывая в скобки и вложенные
/// окружения. Сам разделитель не остаётся.
pub(crate) fn split(tokens: &[Token], is_mark: impl Fn(&Token) -> bool) -> Vec<Vec<Token>> {
    let mut output = vec![Vec::new()];
    let mut depth = 0_i32;
    for token in tokens {
        match &token.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth -= 1,
            Kind::Command(name) if &**name == "begin" => depth += 1,
            Kind::Command(name) if &**name == "end" => depth -= 1,
            _ if depth == 0 && is_mark(token) => {
                output.push(Vec::new());
                continue;
            }
            _ => {}
        }
        if let Some(last) = output.last_mut() {
            last.push(token.clone());
        }
    }
    output
}

/// Убирает пробелы и пустые строки по краям.
pub(crate) fn trim(tokens: &[Token]) -> &[Token] {
    let is_blank = |token: &Token| matches!(token.kind, Kind::Space | Kind::Par);
    let start = tokens.iter().take_while(|token| is_blank(token)).count();
    let rest = &tokens[start..];
    let end = rest
        .iter()
        .rev()
        .take_while(|token| is_blank(token))
        .count();
    &rest[..rest.len() - end]
}
