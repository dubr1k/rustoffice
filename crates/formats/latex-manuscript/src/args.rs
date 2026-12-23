//! Аргументы команд.

use crate::engine::Engine;
use crate::token::{Kind, Token, plain, source, split, trim};

/// Глубже вложенные части не собираются отдельно.
const MAX_DEPTH: usize = 60;

impl Engine<'_> {
    pub(crate) fn next(&mut self) -> Option<Token> {
        if self.is_over {
            return None;
        }
        if self.mouth.is_exhausted() {
            self.stop_endless();
            return None;
        }
        self.mouth.next()
    }

    /// Пробелы не меняют текст между командой и её аргументом.
    fn blanks(&mut self) -> Vec<Token> {
        let mut blanks = Vec::new();
        while let Some(token) = self.next() {
            if token.kind != Kind::Space {
                self.mouth.back(token);
                break;
            }
            blanks.push(token);
        }
        blanks
    }

    pub(crate) fn star(&mut self) -> bool {
        self.sign('*')
    }

    /// Забирает этот знак, если он стоит следующим.
    pub(crate) fn sign(&mut self, wanted: char) -> bool {
        match self.next() {
            Some(token) if token.kind == Kind::Char(wanted) => true,
            Some(token) => {
                self.mouth.back(token);
                false
            }
            None => false,
        }
    }

    /// Обязательный аргумент: группа без скобок или один знак.
    pub(crate) fn required(&mut self) -> Vec<Token> {
        while let Some(token) = self.next() {
            match token.kind {
                Kind::Space | Kind::Par => {}
                Kind::Open => return self.group(),
                // Аргумента нет: группа или вся часть закончилась.
                Kind::Close | Kind::Stop | Kind::Leave => {
                    self.mouth.back(token);
                    return Vec::new();
                }
                _ => return vec![token],
            }
        }
        Vec::new()
    }

    /// Знаки до закрывающей скобки: открывающая уже прочитана.
    pub(crate) fn group(&mut self) -> Vec<Token> {
        self.until(|token| token.kind == Kind::Close)
    }

    /// Знаки до отметки вне скобок. Отметка не возвращается.
    pub(crate) fn until(&mut self, is_mark: impl Fn(&Token) -> bool) -> Vec<Token> {
        let mut output = Vec::new();
        let mut depth = 0_usize;
        while let Some(token) = self.next() {
            if token.kind == Kind::Stop {
                self.mouth.back(token);
                break;
            }
            if depth == 0 && is_mark(&token) {
                break;
            }
            match token.kind {
                Kind::Open => depth += 1,
                Kind::Close => depth = depth.saturating_sub(1),
                _ => {}
            }
            output.push(token);
        }
        output
    }

    /// Аргумент в квадратных скобках.
    pub(crate) fn optional(&mut self) -> Option<Vec<Token>> {
        let blanks = self.blanks();
        if self.sign('[') {
            return Some(self.until(|token| token.kind == Kind::Char(']')));
        }
        self.mouth.push(blanks);
        None
    }

    /// Аргумент, который пишут в скобках, если он есть.
    pub(crate) fn braced(&mut self) -> Option<Vec<Token>> {
        let blanks = self.blanks();
        let token = self.next();
        if token.as_ref().is_some_and(|own| own.kind == Kind::Open) {
            return Some(self.group());
        }
        if let Some(token) = token {
            self.mouth.back(token);
        }
        self.mouth.push(blanks);
        None
    }

    /// Имя, ключ или адрес: аргумент обычным текстом.
    pub(crate) fn name(&mut self) -> String {
        let tokens = self.required();
        self.flat(&tokens)
    }

    /// Текст без оформления. Команды внутри раскрываются.
    pub(crate) fn flat(&mut self, tokens: &[Token]) -> String {
        let tokens = trim(tokens);
        let is_simple = |token: &Token| !matches!(token.kind, Kind::Command(_) | Kind::Math);
        if tokens.iter().all(is_simple) {
            let is_brace = |token: &&Token| !matches!(token.kind, Kind::Open | Kind::Close);
            let known: Vec<Token> = tokens.iter().filter(is_brace).cloned().collect();
            return source(&known).replace("\n\n", " ");
        }
        let pieces = self.inline(tokens.to_vec());
        let paragraph = ro_manuscript::Paragraph {
            pieces,
            ..Default::default()
        };
        paragraph.text().trim().to_owned()
    }

    /// Настройки вида `ключ=значение, ключ`.
    pub(crate) fn settings(&mut self, tokens: &[Token]) -> Vec<(String, Option<Vec<Token>>)> {
        let parts = split(tokens, |token| token.kind == Kind::Char(','));
        let mut output = Vec::new();
        for part in parts {
            let mut halves = split(&part, |token| token.kind == Kind::Char('=')).into_iter();
            let key = source(trim(&halves.next().unwrap_or_default()));
            if key.is_empty() {
                continue;
            }
            // Знак равенства бывает и в самом значении.
            let value = halves.reduce(|mut value, more| {
                value.extend(plain("=", more.first().map_or(self.place, |own| own.place)));
                value.extend(more);
                value
            });
            let value = value.map(|value| unwrapped(trim(&value)).to_vec());
            output.push((key, value));
        }
        output
    }

    /// Глубина отдельно собираемых частей. `false` — глубже нельзя.
    pub(crate) fn descend(&mut self) -> bool {
        self.depth += 1;
        if self.depth > MAX_DEPTH {
            self.stop_endless();
        }
        self.depth <= MAX_DEPTH
    }
}

/// Содержимое скобок, если они охватывают всё значение.
pub(crate) fn unwrapped(tokens: &[Token]) -> &[Token] {
    let [first, inner @ .., last] = tokens else {
        return tokens;
    };
    if first.kind != Kind::Open || last.kind != Kind::Close {
        return tokens;
    }
    let mut depth = 1_i32;
    for token in inner {
        match token.kind {
            Kind::Open => depth += 1,
            Kind::Close => depth -= 1,
            _ => {}
        }
        if depth == 0 {
            return tokens;
        }
    }
    inner
}
