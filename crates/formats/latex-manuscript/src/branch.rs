//! Условия.

use std::rc::Rc;

use crate::define::{Definition, Shape};
use crate::engine::Engine;
use crate::token::{Kind, Token, source};

/// Условия TeX, которые сборщик вычисляет или хотя бы узнаёт при пропуске.
const KNOWN: [&str; 24] = [
    "if",
    "ifx",
    "ifnum",
    "ifdim",
    "ifodd",
    "ifcase",
    "iftrue",
    "iffalse",
    "ifdefined",
    "ifcsname",
    "ifmmode",
    "ifvmode",
    "ifhmode",
    "ifinner",
    "ifcat",
    "ifeof",
    "ifvoid",
    "ifhbox",
    "ifvbox",
    "ifpdf",
    "ifPDFTeX",
    "ifXeTeX",
    "ifLuaTeX",
    "iftutex",
];

impl Engine<'_> {
    pub(crate) fn branch_command(&mut self, name: &str) -> bool {
        match name {
            "newif" => {
                let own = self.next().as_ref().and_then(Token::name).cloned();
                if let Some(word) = own.as_deref().and_then(|own| own.strip_prefix("if")) {
                    self.flags.insert(word.into(), false);
                }
            }
            "fi" => {}
            // Условие было верным: остаток до конца не нужен.
            "else" | "or" => {
                self.skip_branch(false);
            }
            "ifthenelse" => {
                let test = self.required();
                let is_true = self.test(&test);
                self.choose(is_true);
            }
            "IfFileExists" => {
                let file = self.name();
                let is_there = self.supply.has(&file);
                self.choose(is_there);
            }
            "@ifpackageloaded" => {
                let own = self.name();
                let is_loaded = self.packages.contains(&own);
                self.choose(is_loaded);
            }
            "@ifundefined" => {
                let own = self.name();
                let is_known = self.knows(&own);
                self.choose(!is_known);
            }
            "@ifnextchar" => {
                let wanted = self.required();
                let (yes, no) = (self.required(), self.required());
                let next = self.mouth.peek().map(|token| token.kind);
                let is_next = next == wanted.first().map(|token| token.kind.clone());
                self.mouth.push(if is_next { yes } else { no });
            }
            "@ifstar" => {
                let (yes, no) = (self.required(), self.required());
                let is_starred = self.star();
                self.mouth.push(if is_starred { yes } else { no });
            }
            _ => return self.condition(name),
        }
        true
    }

    fn condition(&mut self, name: &str) -> bool {
        if let Some(word) = name.strip_prefix("if")
            && let Some(is_set) = self.flags.get(word).copied()
        {
            self.enter(is_set);
            return true;
        }
        for (ending, value) in [("true", true), ("false", false)] {
            if let Some(word) = name.strip_suffix(ending)
                && let Some(flag) = self.flags.get_mut(word)
            {
                *flag = value;
                return true;
            }
        }
        if !KNOWN.contains(&name) {
            return false;
        }
        let is_true = match name {
            "iftrue" | "ifpdf" | "ifPDFTeX" => true,
            "ifx" => {
                let (first, second) = (self.next(), self.next());
                self.is_same(first.as_ref(), second.as_ref())
            }
            "if" | "ifcat" => {
                let (first, second) = (self.expanded(), self.expanded());
                first.map(|own| own.kind) == second.map(|own| own.kind)
            }
            "ifnum" | "ifdim" => {
                let (left, sign, right) = (self.quantity(), self.comparison(), self.quantity());
                match sign {
                    '<' => left < right,
                    '>' => left > right,
                    _ => (left - right).abs() < 1e-6,
                }
            }
            "ifodd" => self.quantity() as i64 % 2 != 0,
            "ifcase" => {
                let wanted = self.quantity();
                let mut at = 0.0;
                while at < wanted {
                    if !self.skip_branch(true) {
                        return true;
                    }
                    at += 1.0;
                }
                return true;
            }
            "ifdefined" => {
                let own = self.next();
                let own = own.as_ref().and_then(Token::name);
                own.is_some_and(|own| self.knows(own))
            }
            "ifcsname" => {
                let own = self.until(|token| token.is_command("endcsname"));
                let own = self.flat(&own);
                self.knows(&own)
            }
            _ => false,
        };
        self.enter(is_true);
        true
    }

    fn enter(&mut self, is_true: bool) {
        if !is_true {
            self.skip_branch(true);
        }
    }

    /// Пропускает ветвь вместе с вложенными условиями. `true` — остановился на
    /// следующей ветви, `false` — на конце условия.
    fn skip_branch(&mut self, stops_at_else: bool) -> bool {
        let mut depth = 0_usize;
        while let Some(token) = self.next() {
            if token.kind == Kind::Stop {
                self.mouth.back(token);
                return false;
            }
            let Some(name) = token.name() else { continue };
            match &**name {
                "fi" if depth == 0 => return false,
                "fi" => depth -= 1,
                "else" | "or" if depth == 0 && stops_at_else => return true,
                other => {
                    let word = other.strip_prefix("if");
                    let is_own = word.is_some_and(|word| self.flags.contains_key(word));
                    depth += usize::from(is_own || KNOWN.contains(&other));
                }
            }
        }
        false
    }

    /// Следующий знак после раскрытия команд документа.
    fn expanded(&mut self) -> Option<Token> {
        loop {
            let token = self.next()?;
            if !self.expand(&token) {
                return Some(token);
            }
        }
    }

    fn is_same(&self, first: Option<&Token>, second: Option<&Token>) -> bool {
        let (Some(first), Some(second)) = (first, second) else {
            return false;
        };
        if first.kind == second.kind {
            return true;
        }
        let own = |token: &Token| -> Option<Rc<Definition>> {
            token.name().and_then(|name| self.macros.get(name)).cloned()
        };
        match (own(first).as_deref(), own(second).as_deref()) {
            (
                Some(Definition::Macro {
                    shape: Shape::List(left),
                    body,
                }),
                Some(Definition::Macro {
                    shape: Shape::List(right),
                    body: other,
                }),
            ) => {
                let kinds = |tokens: &[Token]| -> Vec<Kind> {
                    tokens.iter().map(|token| token.kind.clone()).collect()
                };
                left == right && kinds(body) == kinds(other)
            }
            // Обе команды не заданы.
            (None, None) => {
                let is_free = |token: &Token| token.name().is_some_and(|name| !self.knows(name));
                is_free(first) && is_free(second)
            }
            _ => false,
        }
    }

    fn comparison(&mut self) -> char {
        while let Some(token) = self.next() {
            match token.kind {
                Kind::Space => {}
                Kind::Char(sign @ ('<' | '>' | '=')) => return sign,
                _ => {
                    self.mouth.back(token);
                    break;
                }
            }
        }
        '='
    }

    /// Условие `\ifthenelse`: сравнение чисел, строк или флаг.
    fn test(&mut self, tokens: &[Token]) -> bool {
        let mut rest = tokens.iter().filter(|token| token.kind != Kind::Space);
        let first = rest.next().and_then(Token::name).cloned();
        match first.as_deref() {
            Some("not") => {
                let at = tokens.iter().position(|token| token.is_command("not"));
                return !self.test(&tokens[at.map_or(0, |at| at + 1)..]);
            }
            Some(kind @ ("equal" | "boolean" | "isodd" | "isundefined")) => {
                let kind = kind.to_owned();
                let at = tokens.iter().position(|token| token.is_command(&kind));
                let place = self.place;
                let mut inner = tokens[at.map_or(0, |at| at + 1)..].to_vec();
                inner.push(Token::new(Kind::Stop, place));
                self.mouth.push(inner);
                let answer = match kind.as_str() {
                    "equal" => self.name() == self.name(),
                    "boolean" => {
                        let own = self.name();
                        self.flags.get(own.as_str()).copied().unwrap_or(false)
                    }
                    "isodd" => {
                        let own = self.required();
                        self.number(&own) % 2 != 0
                    }
                    _ => {
                        let own = source(&self.required());
                        !self.knows(own.trim_start_matches('\\'))
                    }
                };
                self.until(|_| false);
                self.next();
                return answer;
            }
            _ => {}
        }
        for sign in ['<', '>', '='] {
            let is_sign = |token: &Token| token.kind == Kind::Char(sign);
            let Some(at) = tokens.iter().position(is_sign) else {
                continue;
            };
            let (left, right) = (self.number(&tokens[..at]), self.number(&tokens[at + 1..]));
            return match sign {
                '<' => left < right,
                '>' => left > right,
                _ => left == right,
            };
        }
        false
    }
}
