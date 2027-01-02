use std::sync::Arc;

use crate::fault::Fault;

#[derive(Debug, Clone, PartialEq)]
pub(super) enum Kind {
    Number(f64),
    Text(Arc<str>),
    Name(Arc<str>),
    Table(Arc<str>),
    Column(Arc<str>),
    Sign(&'static str),
    End,
}

#[derive(Debug, Clone)]
pub(super) struct Token {
    pub kind: Kind,
    pub start: usize,
}

const SIGNS: [&str; 21] = [
    "&&", "||", "==", "<>", "<=", ">=", "+", "-", "*", "/", "^", "&", "=", "<", ">", "(", ")", "{",
    "}", ",", ";",
];

pub(super) fn wrong(source: &str, at: usize, russian: &str, english: &str) -> Fault {
    let before = &source[..at.min(source.len())];
    let line = before.matches('\n').count() + 1;
    let column = before.rsplit('\n').next().unwrap_or("").chars().count() + 1;
    Fault::new(
        format!("строка {line}, знак {column}: {russian}"),
        format!("line {line}, column {column}: {english}"),
    )
}

pub(super) fn tokens(source: &str) -> Result<Vec<Token>, Fault> {
    let mut output = Vec::new();
    let mut at = 0;
    while let Some(letter) = source[at..].chars().next() {
        let rest = &source[at..];
        if letter.is_whitespace() || letter == '\u{feff}' {
            at += letter.len_utf8();
            continue;
        }
        if rest.starts_with("//") || rest.starts_with("--") {
            at += rest.find('\n').unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("/*") {
            at += rest
                .find("*/")
                .ok_or_else(|| wrong(source, at, "примечание не закрыто", "unclosed comment"))?
                + 2;
            continue;
        }
        let (kind, length) = token(rest)
            .ok_or_else(|| wrong(source, at, "неожиданный знак", "unexpected character"))?;
        output.push(Token { kind, start: at });
        at += length;
    }
    output.push(Token {
        kind: Kind::End,
        start: source.len(),
    });
    Ok(output)
}

/// Текст до закрывающего знака. Удвоенный знак входит в текст.
fn enclosed(rest: &str, close: char) -> Option<(Arc<str>, usize)> {
    let mut output = String::new();
    let mut at = 1;
    loop {
        let letter = rest[at..].chars().next()?;
        at += letter.len_utf8();
        if letter == close {
            if !rest[at..].starts_with(close) {
                return Some((output.into(), at));
            }
            at += close.len_utf8();
        }
        output.push(letter);
    }
}

fn token(rest: &str) -> Option<(Kind, usize)> {
    let first = rest.chars().next()?;
    match first {
        '"' => return enclosed(rest, '"').map(|(text, length)| (Kind::Text(text), length)),
        '\'' => return enclosed(rest, '\'').map(|(text, length)| (Kind::Table(text), length)),
        '[' => return enclosed(rest, ']').map(|(text, length)| (Kind::Column(text), length)),
        _ => {}
    }
    let bytes = rest.as_bytes();
    if first.is_ascii_digit() || (first == '.' && bytes.get(1).is_some_and(u8::is_ascii_digit)) {
        let digits = |mut at: usize| {
            while bytes.get(at).is_some_and(u8::is_ascii_digit) {
                at += 1;
            }
            at
        };
        let mut at = digits(0);
        if bytes.get(at) == Some(&b'.') {
            at = digits(at + 1);
        }
        if matches!(bytes.get(at), Some(b'e' | b'E')) {
            let signed = at + 1 + usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
            if digits(signed) > signed {
                at = digits(signed);
            }
        }
        return Some((Kind::Number(rest[..at].parse().ok()?), at));
    }
    if first.is_alphabetic() || first == '_' {
        let length = rest
            .find(|letter: char| !(letter.is_alphanumeric() || matches!(letter, '_' | '.')))
            .unwrap_or(rest.len());
        return Some((Kind::Name(rest[..length].into()), length));
    }
    let sign = SIGNS.iter().find(|sign| rest.starts_with(**sign))?;
    Some((Kind::Sign(sign), sign.len()))
}
