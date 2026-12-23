//! Процедуры модуля для списка и переходов.

use crate::{Token, TokenKind, tokens};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ProcedureKind {
    Sub,
    Function,
    Get,
    Let,
    Set,
}

impl ProcedureKind {
    pub fn id(self) -> &'static str {
        match self {
            Self::Sub => "sub",
            Self::Function => "function",
            Self::Get => "property_get",
            Self::Let => "property_let",
            Self::Set => "property_set",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Procedure {
    pub name: String,
    pub kind: ProcedureKind,
    pub is_private: bool,
    /// Есть ли параметры. Такую процедуру из списка не запустить.
    pub has_parameters: bool,
    /// Первая и последняя строки с единицы.
    pub first: usize,
    pub last: usize,
}

/// Находит процедуры. Незакрытая продолжается до следующей.
pub fn procedures(text: &str) -> Vec<Procedure> {
    let tokens = tokens(text);
    let mut output: Vec<Procedure> = Vec::new();
    let mut is_open = false;
    let (mut line, mut seen) = (1, 0);
    let is_end = |token: &Token| {
        let is_colon = token.kind == TokenKind::Sign && &text[token.range.clone()] == ":";
        token.kind == TokenKind::LineEnd || is_colon
    };
    for statement in tokens.split(is_end) {
        let words: Vec<&str> = statement
            .iter()
            .filter(|token| token.kind != TokenKind::Comment)
            .map(|token| &text[token.range.clone()])
            .collect();
        let Some(first) = statement.first() else {
            continue;
        };
        // Одна лексема может занимать несколько строк, поэтому строки
        // считаются по тексту.
        line += text[seen..first.range.start].matches('\n').count();
        seen = first.range.start;
        if let Some(procedure) = head(&words, line) {
            if let Some(last) = output.last_mut().filter(|_| is_open) {
                last.last = line.saturating_sub(1).max(last.first);
            }
            output.push(procedure);
            is_open = true;
        } else if is_open && is_tail(&words) {
            if let Some(last) = output.last_mut() {
                last.last = line;
            }
            is_open = false;
        }
    }
    let lines = text.lines().count();
    if let Some(last) = output.last_mut().filter(|_| is_open) {
        last.last = lines.max(last.first);
    }
    output
}

/// `Private Static Function Name(…)`.
fn head(words: &[&str], line: usize) -> Option<Procedure> {
    let is = |word: &str, known: &[&str]| known.iter().any(|own| word.eq_ignore_ascii_case(own));
    let mut rest = words;
    let mut is_private = false;
    while let [word, after @ ..] = rest
        && is(word, &["public", "private", "friend", "global", "static"])
    {
        is_private |= is(word, &["private"]);
        rest = after;
    }
    let (kind, rest) = match rest {
        [word, rest @ ..] if is(word, &["sub"]) => (ProcedureKind::Sub, rest),
        [word, rest @ ..] if is(word, &["function"]) => (ProcedureKind::Function, rest),
        [word, kind, rest @ ..] if is(word, &["property"]) => {
            let kind = match kind.to_ascii_lowercase().as_str() {
                "get" => ProcedureKind::Get,
                "let" => ProcedureKind::Let,
                "set" => ProcedureKind::Set,
                _ => return None,
            };
            (kind, rest)
        }
        _ => return None,
    };
    let [name, rest @ ..] = rest else {
        return None;
    };
    Some(Procedure {
        name: name
            .trim_end_matches(['%', '&', '!', '#', '@', '$', '^'])
            .to_owned(),
        kind,
        is_private,
        has_parameters: matches!(rest, ["(", next, ..] if *next != ")"),
        first: line,
        last: line,
    })
}

fn is_tail(words: &[&str]) -> bool {
    let [end, kind, ..] = words else {
        return false;
    };
    let kinds = ["sub", "function", "property"];
    end.eq_ignore_ascii_case("end") && kinds.iter().any(|own| kind.eq_ignore_ascii_case(own))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedures_know_their_lines() {
        let text = "Option Explicit\n\nPublic Sub Main()\n x = _\n 1\nEnd Sub\n\
            Private Function Sum(a, _\n b) As Long\nEnd Function\nProperty Get Name() As String\n";
        let found = procedures(text);
        let names: Vec<(&str, usize, usize)> = found
            .iter()
            .map(|own| (&*own.name, own.first, own.last))
            .collect();
        assert_eq!(names, [("Main", 3, 6), ("Sum", 7, 9), ("Name", 10, 10)]);
        assert!(!found[0].has_parameters && found[1].has_parameters);
        assert!(found[1].is_private && found[2].kind == ProcedureKind::Get);
    }

    #[test]
    fn declarations_are_not_procedures() {
        let text = "Declare Function Beep Lib \"kernel32\" () As Long\nEnd\n";
        assert!(procedures(text).is_empty());
    }
}
