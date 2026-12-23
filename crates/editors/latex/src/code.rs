//! Знаки исходника вместе с парами скобок.

use std::ops::Range;

use crate::token::{Token, TokenKind, tokens};

/// Разобранный исходник. Аргументы находятся без повторного просмотра, поэтому
/// время чтения растёт вместе с длиной текста, а не с её квадратом.
pub struct Code<'a> {
    pub text: &'a str,
    tokens: Vec<Token>,
    /// Номер парной скобки для каждого знака.
    pairs: Vec<Option<usize>>,
}

impl<'a> Code<'a> {
    pub fn new(text: &'a str) -> Self {
        Self::of(text, false)
    }

    /// Файл стиля или класса: `@` в нём — буква.
    pub fn package(text: &'a str) -> Self {
        Self::of(text, true)
    }

    fn of(text: &'a str, is_package: bool) -> Self {
        let tokens = tokens(text, is_package);
        let pairs = pairs(&tokens);
        Self {
            text,
            tokens,
            pairs,
        }
    }

    pub fn tokens(&self) -> &[Token] {
        &self.tokens
    }

    pub fn kind(&self, index: usize) -> Option<TokenKind> {
        self.tokens.get(index).map(|token| token.kind)
    }

    /// Текст знака.
    pub fn word(&self, index: usize) -> &'a str {
        let token = self.tokens.get(index);
        token.map_or("", |token| &self.text[token.range.clone()])
    }

    /// Имя команды без черты.
    pub fn command(&self, index: usize) -> Option<&'a str> {
        (self.kind(index)? == TokenKind::Command).then(|| &self.word(index)[1..])
    }

    /// Номер закрывающей скобки.
    pub fn pair(&self, index: usize) -> Option<usize> {
        self.pairs.get(index).copied().flatten()
    }

    /// Первый знак после пробелов и примечаний.
    pub fn skip(&self, mut index: usize) -> usize {
        while let Some(TokenKind::Blank | TokenKind::Comment) = self.kind(index) {
            index += 1;
        }
        index
    }

    /// Аргумент в фигурных скобках: номера знаков внутри и номер следующего.
    pub fn group(&self, index: usize) -> Option<(Range<usize>, usize)> {
        self.inside(self.skip(index), TokenKind::Open)
    }

    /// Необязательный аргумент в квадратных скобках.
    pub fn option(&self, index: usize) -> Option<(Range<usize>, usize)> {
        self.inside(self.skip(index), TokenKind::OpenBracket)
    }

    fn inside(&self, open: usize, kind: TokenKind) -> Option<(Range<usize>, usize)> {
        if self.kind(open)? != kind {
            return None;
        }
        let close = self.pair(open)?;
        Some((open + 1..close, close + 1))
    }

    /// Номер знака после звёздочки, если она стоит сразу за командой.
    pub fn star(&self, index: usize) -> (bool, usize) {
        match self.kind(index) {
            Some(TokenKind::Star) => (true, index + 1),
            _ => (false, index),
        }
    }

    /// Место знаков в исходнике.
    pub fn place(&self, tokens: Range<usize>) -> Range<usize> {
        let start = |index: usize| {
            let token = self.tokens.get(index);
            token.map_or(self.text.len(), |token| token.range.start)
        };
        if tokens.is_empty() {
            let at = start(tokens.start);
            return at..at;
        }
        let last = self.tokens.get(tokens.end - 1);
        start(tokens.start)..last.map_or(self.text.len(), |token| token.range.end)
    }

    /// Исходный текст знаков.
    pub fn slice(&self, tokens: Range<usize>) -> &'a str {
        &self.text[self.place(tokens)]
    }
}

fn pairs(tokens: &[Token]) -> Vec<Option<usize>> {
    let mut pairs = vec![None; tokens.len()];
    let mut open: Vec<usize> = Vec::new();
    for (index, token) in tokens.iter().enumerate() {
        match token.kind {
            TokenKind::Open | TokenKind::OpenBracket => open.push(index),
            TokenKind::Close => {
                // Квадратная скобка без пары — обычный знак текста.
                while let Some(last) = open.pop() {
                    if tokens[last].kind == TokenKind::Open {
                        pairs[last] = Some(index);
                        break;
                    }
                }
            }
            TokenKind::CloseBracket => {
                if let Some(last) = open.last().copied()
                    && tokens[last].kind == TokenKind::OpenBracket
                {
                    open.pop();
                    pairs[last] = Some(index);
                }
            }
            _ => {}
        }
    }
    pairs
}
