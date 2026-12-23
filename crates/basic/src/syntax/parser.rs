//! Чтение лексем: общие приёмы разбора и ошибки.

use std::rc::Rc;

use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

use super::{Module, Name, condition};
use crate::{Token, TokenKind, tokens};

/// Глубже настоящий код не вкладывают, а рекурсия разбора должна кончаться.
const MAX_DEPTH: usize = 200;

/// Место, которое не удалось разобрать.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Problem {
    /// Строка с единицы.
    pub line: usize,
    pub text: Phrase,
    /// Слово, на котором разбор остановился.
    pub word: String,
}

impl Problem {
    pub(crate) fn new(line: usize, text: Phrase, word: impl Into<String>) -> Self {
        Self {
            line,
            text,
            word: word.into(),
        }
    }

    pub(super) fn unexpected(line: usize) -> Self {
        let text = Phrase::new(
            "условие сборки не на месте",
            "misplaced conditional directive",
        );
        Self::new(line, text, "")
    }

    pub(super) fn at(mut self, line: usize) -> Self {
        self.line = line;
        self
    }
}

impl Localize for Problem {
    fn localize(&self, language: Language) -> String {
        let (line, text) = (self.line, self.text.get(language));
        if self.word.is_empty() {
            return tr!(language, "строка {line}: {text}", "line {line}: {text}");
        }
        let word = &self.word;
        tr!(
            language,
            "строка {line}: {text}: «{word}»",
            "line {line}: {text}: “{word}”"
        )
    }
}

localized_error!(Problem);

/// Разбирает модуль. `constants` — условные постоянные проекта.
pub fn parse(text: &str, constants: &str) -> Result<Module, Problem> {
    let text = condition::choose(text, constants)?;
    Parser::new(&text).module()
}

pub(super) type Parsed<T> = Result<T, Problem>;

pub(crate) struct Parser<'a> {
    text: &'a str,
    tokens: Vec<Token>,
    /// Строка каждой лексемы.
    lines: Vec<usize>,
    pub(super) at: usize,
    depth: usize,
    /// Сколько ещё внешних циклов закрыло последнее `Next`.
    pub(super) closed: usize,
}

impl<'a> Parser<'a> {
    pub(super) fn new(text: &'a str) -> Self {
        let mut tokens = tokens(text);
        tokens.retain(|token| token.kind != TokenKind::Comment);
        let (mut line, mut seen) = (1, 0);
        let lines = tokens.iter().map(|token| {
            line += text[seen..token.range.start].matches('\n').count();
            seen = token.range.start;
            line
        });
        Self {
            text,
            lines: lines.collect(),
            tokens,
            at: 0,
            depth: 0,
            closed: 0,
        }
    }

    pub(super) fn line(&self) -> usize {
        let known = self.lines.get(self.at).or(self.lines.last());
        known.copied().unwrap_or(1)
    }

    pub(super) fn kind(&self) -> Option<TokenKind> {
        self.kind_at(self.at)
    }

    pub(super) fn kind_at(&self, at: usize) -> Option<TokenKind> {
        self.tokens.get(at).map(|token| token.kind)
    }

    pub(super) fn word_at(&self, at: usize) -> &'a str {
        let token = self.tokens.get(at);
        token.map_or("", |token| &self.text[token.range.clone()])
    }

    /// Текст текущей лексемы. В конце — пустая строка.
    pub(super) fn word(&self) -> &'a str {
        self.word_at(self.at)
    }

    pub(super) fn fail<T>(&self, text: Phrase) -> Parsed<T> {
        Err(Problem::new(self.line(), text, self.word().trim()))
    }

    pub(super) fn unexpected<T>(&self) -> Parsed<T> {
        self.fail(match self.is_end() {
            true => Phrase::new("строка не закончена", "the statement is incomplete"),
            false => Phrase::new("здесь этого быть не может", "unexpected here"),
        })
    }

    /// Кончился ли оператор. В однострочном `If` его кончает и `Else`.
    pub(super) fn is_end(&self) -> bool {
        let is_over = matches!(self.kind(), None | Some(TokenKind::LineEnd));
        is_over || self.is_sign(":") || self.is("else")
    }

    pub(super) fn is_sign(&self, sign: &str) -> bool {
        self.kind() == Some(TokenKind::Sign) && self.word() == sign
    }

    /// Слово языка в любом регистре. Имя в скобках им не считается.
    pub(super) fn is(&self, word: &str) -> bool {
        self.is_at(self.at, word)
    }

    pub(super) fn is_at(&self, at: usize, word: &str) -> bool {
        let is_word = self.kind_at(at) == Some(TokenKind::Word);
        is_word && self.word_at(at).eq_ignore_ascii_case(word)
    }

    pub(super) fn take(&mut self, word: &str) -> bool {
        let found = self.is(word);
        self.at += usize::from(found);
        found
    }

    pub(super) fn take_sign(&mut self, sign: &str) -> bool {
        let found = self.is_sign(sign);
        self.at += usize::from(found);
        found
    }

    pub(super) fn expect(&mut self, word: &str) -> Parsed<()> {
        if self.take(word) {
            return Ok(());
        }
        self.unexpected()
    }

    pub(super) fn expect_sign(&mut self, sign: &str) -> Parsed<()> {
        if self.take_sign(sign) {
            return Ok(());
        }
        self.unexpected()
    }

    /// Стоит ли перед текущей лексемой пробел.
    pub(super) fn has_space(&self) -> bool {
        let before = self.at.checked_sub(1).and_then(|at| self.tokens.get(at));
        let own = self.tokens.get(self.at);
        matches!((before, own), (Some(one), Some(other)) if one.range.end < other.range.start)
    }

    /// Имя и знак его типа. Скобки вокруг имени снимаются.
    pub(super) fn name(&mut self) -> Parsed<(Name, Option<char>)> {
        let word = match self.kind() {
            Some(TokenKind::Word) => self.word(),
            Some(TokenKind::Bracketed) => self.word().trim_matches(['[', ']']),
            _ => return self.unexpected(),
        };
        self.at += 1;
        let name = word.trim_end_matches(['%', '&', '!', '#', '@', '$', '^']);
        let mark = word[name.len()..].chars().next();
        Ok((name.to_lowercase().into(), mark))
    }

    /// Имя, как его написал автор.
    pub(super) fn title(&self) -> Rc<str> {
        let name = self.word().trim_matches(['[', ']']);
        name.trim_end_matches(['%', '&', '!', '#', '@', '$', '^'])
            .into()
    }

    /// Пропускает остаток оператора.
    pub(super) fn skip(&mut self) {
        while !self.is_end() {
            self.at += 1;
        }
    }

    /// Пропускает концы строк и двоеточия.
    pub(super) fn separators(&mut self) {
        while self.kind() == Some(TokenKind::LineEnd) || self.is_sign(":") {
            self.at += 1;
        }
    }

    /// Проверяет, что оператор закончен.
    pub(super) fn finish(&mut self) -> Parsed<()> {
        match self.is_end() {
            true => Ok(()),
            false => self.unexpected(),
        }
    }

    pub(super) fn nested<T>(&mut self, read: impl FnOnce(&mut Self) -> Parsed<T>) -> Parsed<T> {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            return self.fail(Phrase::new(
                "слишком глубокая вложенность",
                "nested too deeply",
            ));
        }
        let output = read(self);
        self.depth -= 1;
        output
    }

    /// Список через запятую, не меньше одного.
    pub(super) fn list<T>(
        &mut self,
        mut read: impl FnMut(&mut Self) -> Parsed<T>,
    ) -> Parsed<Vec<T>> {
        let mut output = vec![read(self)?];
        while self.take_sign(",") {
            output.push(read(self)?);
        }
        Ok(output)
    }
}
