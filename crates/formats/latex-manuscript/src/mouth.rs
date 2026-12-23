//! Чтение исходника по знаку. Файл читается только вперёд и по требованию,
//! поэтому `\verb`, `\makeatletter` и `\endinput` действуют с того места, где
//! стоят.

use std::rc::Rc;

use crate::token::{Kind, Place, Token, source};

/// Сколько знаков может ждать своей очереди. Больше даёт только команда,
/// которая раскрывается сама в себя.
const MAX_WAITING: usize = 2_000_000;
/// Сколько знаков читается за одну сборку.
const MAX_READ: usize = 12_000_000;

/// Что TeX делает с пробелами в этом месте строки.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum State {
    /// Начало строки: пустая строка заканчивает абзац.
    New,
    Middle,
    /// Пробелы уже не нужны.
    Skip,
}

struct Reader {
    file: u32,
    text: Rc<str>,
    at: usize,
    state: State,
    /// Была ли `@` буквой до этого файла.
    had_letter_at: bool,
}

enum Source {
    File(Reader),
    /// Знаки в обратном порядке.
    List(Vec<Token>),
}

pub(crate) struct Mouth {
    sources: Vec<Source>,
    pub has_letter_at: bool,
    waiting: usize,
    read: usize,
}

impl Mouth {
    pub fn new() -> Self {
        Self {
            sources: Vec::new(),
            has_letter_at: false,
            waiting: 0,
            read: 0,
        }
    }

    /// Команды раскрываются слишком долго: сборку пора закончить.
    pub fn is_exhausted(&self) -> bool {
        self.waiting > MAX_WAITING || self.read > MAX_READ
    }

    pub fn open(&mut self, file: u32, text: Rc<str>, is_package: bool) {
        let at = if text.starts_with('\u{FEFF}') { 3 } else { 0 };
        self.sources.push(Source::File(Reader {
            file,
            text,
            at,
            state: State::New,
            had_letter_at: self.has_letter_at,
        }));
        self.has_letter_at = is_package;
    }

    /// Файлы, которые читаются сейчас.
    pub fn files(&self) -> impl Iterator<Item = u32> {
        self.sources.iter().filter_map(|source| match source {
            Source::File(reader) => Some(reader.file),
            Source::List(_) => None,
        })
    }

    /// Заканчивает чтение текущего файла.
    pub fn close(&mut self) {
        while let Some(source) = self.sources.pop() {
            match source {
                Source::File(reader) => {
                    self.has_letter_at = reader.had_letter_at;
                    return;
                }
                Source::List(tokens) => self.waiting -= tokens.len(),
            }
        }
    }

    /// Эти знаки будут прочитаны следующими.
    pub fn push(&mut self, mut tokens: Vec<Token>) {
        if tokens.is_empty() {
            return;
        }
        tokens.reverse();
        self.waiting += tokens.len();
        self.sources.push(Source::List(tokens));
    }

    pub fn back(&mut self, token: Token) {
        self.waiting += 1;
        match self.sources.last_mut() {
            Some(Source::List(tokens)) => tokens.push(token),
            _ => self.sources.push(Source::List(vec![token])),
        }
    }

    pub fn next(&mut self) -> Option<Token> {
        self.read += 1;
        loop {
            match self.sources.last_mut()? {
                Source::List(tokens) => {
                    if let Some(token) = tokens.pop() {
                        self.waiting -= 1;
                        return Some(token);
                    }
                }
                Source::File(reader) => {
                    if let Some(token) = reader.next(self.has_letter_at) {
                        return Some(token);
                    }
                    self.has_letter_at = reader.had_letter_at;
                }
            }
            self.sources.pop();
        }
    }

    pub fn peek(&mut self) -> Option<Token> {
        let token = self.next()?;
        self.back(token.clone());
        Some(token)
    }

    /// Текст до отметки без разбора. Отметка пропускается. `None` — её нет.
    pub fn raw(&mut self, mark: &str) -> Option<String> {
        while let Some(Source::List(tokens)) = self.sources.last() {
            if !tokens.is_empty() {
                break;
            }
            self.sources.pop();
        }
        match self.sources.last_mut()? {
            Source::File(reader) => reader.raw(mark),
            Source::List(tokens) => {
                // Аргумент команды уже разобран, исходник восстанавливается.
                let all: Vec<Token> = tokens.iter().rev().cloned().collect();
                let mut text = String::new();
                for (index, token) in all.iter().enumerate() {
                    text.push_str(&source(std::slice::from_ref(token)));
                    if text.ends_with(mark) {
                        text.truncate(text.len() - mark.len());
                        tokens.truncate(all.len() - index - 1);
                        self.waiting -= index + 1;
                        return Some(text);
                    }
                }
                None
            }
        }
    }

    /// Один знак исходника без разбора: им ограничен код в `\verb`.
    pub fn symbol(&mut self) -> Option<char> {
        if let Some(Source::File(reader)) = self.sources.last_mut() {
            let symbol = reader.text[reader.at..].chars().next()?;
            reader.at += symbol.len_utf8();
            return Some(symbol);
        }
        source(&[self.next()?]).chars().next()
    }
}

impl Reader {
    fn place(&self, at: usize) -> Place {
        Place {
            file: self.file,
            at: u32::try_from(at).unwrap_or(u32::MAX),
        }
    }

    fn raw(&mut self, mark: &str) -> Option<String> {
        let rest = &self.text[self.at..];
        let length = rest.find(mark)?;
        let text = rest[..length].to_owned();
        self.at += length + mark.len();
        self.state = State::Middle;
        Some(text)
    }

    fn next(&mut self, has_letter_at: bool) -> Option<Token> {
        loop {
            let start = self.at;
            let symbol = self.text[start..].chars().next()?;
            self.at += symbol.len_utf8();
            let was = self.state;
            let kind = match symbol {
                '\r' if self.text[self.at..].starts_with('\n') => continue,
                '\n' | '\r' => {
                    self.state = State::New;
                    match was {
                        State::New => Kind::Par,
                        State::Middle => Kind::Space,
                        State::Skip => continue,
                    }
                }
                '%' => {
                    let rest = &self.text[self.at..];
                    self.at += rest.find('\n').map_or(rest.len(), |length| length + 1);
                    self.state = State::New;
                    continue;
                }
                symbol if symbol.is_control() || symbol == ' ' => {
                    if was != State::Middle {
                        continue;
                    }
                    self.state = State::Skip;
                    Kind::Space
                }
                '\\' => self.command(has_letter_at),
                other => {
                    self.state = State::Middle;
                    match other {
                        '{' => Kind::Open,
                        '}' => Kind::Close,
                        '$' => Kind::Math,
                        '&' => Kind::Cell,
                        '^' => Kind::Sup,
                        '_' => Kind::Sub,
                        '#' => Kind::Hash,
                        '~' => Kind::Char('\u{A0}'),
                        other => Kind::Char(other),
                    }
                }
            };
            return Some(Token::new(kind, self.place(start)));
        }
    }

    fn command(&mut self, has_letter_at: bool) -> Kind {
        let rest = &self.text[self.at..];
        let is_letter = |one: char| one.is_ascii_alphabetic() || one == '@' && has_letter_at;
        let length = rest.find(|one| !is_letter(one)).unwrap_or(rest.len());
        if length > 0 {
            let name = rest[..length].into();
            self.at += length;
            self.state = State::Skip;
            return Kind::Command(name);
        }
        match rest.chars().next() {
            None => Kind::Command(" ".into()),
            Some(symbol) if symbol.is_whitespace() => {
                self.at += symbol.len_utf8();
                self.state = match symbol {
                    '\n' => State::New,
                    _ => State::Skip,
                };
                Kind::Command(" ".into())
            }
            Some(symbol) => {
                self.at += symbol.len_utf8();
                self.state = State::Middle;
                Kind::Command(symbol.to_string().into())
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(text: &str) -> Vec<Kind> {
        let mut mouth = Mouth::new();
        mouth.open(0, text.into(), false);
        std::iter::from_fn(|| mouth.next().map(|token| token.kind)).collect()
    }

    #[test]
    fn blank_lines_and_comments_follow_tex() {
        assert_eq!(
            kinds("a % b\n  c\n\n\\x  y"),
            [
                Kind::Char('a'),
                Kind::Space,
                Kind::Char('c'),
                Kind::Space,
                Kind::Par,
                Kind::Command("x".into()),
                Kind::Char('y'),
            ]
        );
    }

    #[test]
    fn raw_text_is_read_from_both_sources() {
        let mut mouth = Mouth::new();
        mouth.open(0, "\\a%b|c".into(), false);
        assert_eq!(mouth.raw("|").as_deref(), Some("\\a%b"));
        mouth.push(vec![
            Token::command("x", Place::default()),
            Token::new(Kind::Char('|'), Place::default()),
        ]);
        assert_eq!(mouth.raw("|").as_deref(), Some("\\x"));
        assert_eq!(mouth.next().map(|token| token.kind), Some(Kind::Char('c')));
    }
}
