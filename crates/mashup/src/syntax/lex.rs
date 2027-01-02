use std::sync::Arc;

use crate::fault::Fault;

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Kind {
    /// Имя, в том числе с точками: `Table.SelectRows`, `#date`.
    Name(Arc<str>),
    /// `#"Имя с пробелом"`.
    Quoted(Arc<str>),
    Word(&'static str),
    Number(f64),
    Text(Arc<str>),
    Sign(&'static str),
    End,
}

#[derive(Debug, Clone)]
pub(crate) struct Token {
    pub kind: Kind,
    pub start: usize,
    pub end: usize,
}

const WORDS: [&str; 20] = [
    "and",
    "as",
    "catch",
    "each",
    "else",
    "error",
    "false",
    "if",
    "in",
    "is",
    "let",
    "meta",
    "not",
    "null",
    "or",
    "otherwise",
    "then",
    "true",
    "try",
    "type",
];

const SIGNS: [&str; 29] = [
    "...", "..", "=>", "<=", ">=", "<>", "??", ",", ";", "=", "<", ">", "+", "-", "*", "/", "&",
    "(", ")", "[", "]", "{", "}", "@", "?", "!", ":", "|", "%",
];

pub(crate) fn tokens(source: &str) -> Result<Vec<Token>, Fault> {
    let mut output = Vec::new();
    let mut at = 0;
    while let Some(next) = source[at..].chars().next() {
        let rest = &source[at..];
        if next.is_whitespace() || next == '\u{feff}' {
            at += next.len_utf8();
            continue;
        }
        if rest.starts_with("//") {
            at += rest.find(['\n', '\r']).unwrap_or(rest.len());
            continue;
        }
        if rest.starts_with("/*") {
            let end = rest.find("*/").ok_or_else(|| {
                Fault::syntax(
                    at,
                    source,
                    "примечание не закрыто",
                    "the comment is not closed",
                )
            })?;
            at += end + 2;
            continue;
        }
        let (kind, length) = token(rest, at, source)?;
        output.push(Token {
            kind,
            start: at,
            end: at + length,
        });
        at += length;
    }
    output.push(Token {
        kind: Kind::End,
        start: source.len(),
        end: source.len(),
    });
    Ok(output)
}

fn token(rest: &str, at: usize, source: &str) -> Result<(Kind, usize), Fault> {
    let first = rest.chars().next().unwrap_or_default();
    if first == '"' {
        let (text, length) = text(rest, at, source)?;
        return Ok((Kind::Text(text.into()), length));
    }
    if rest.starts_with("#\"") {
        let (name, length) = text(&rest[1..], at, source)?;
        return Ok((Kind::Quoted(name.into()), length + 1));
    }
    let digit = |text: &str| text.starts_with(|c: char| c.is_ascii_digit());
    if digit(rest) || (first == '.' && digit(&rest[1..])) {
        return number(rest).ok_or_else(|| {
            Fault::syntax(at, source, "число записано с ошибкой", "malformed number")
        });
    }
    if first == '#' || is_start(first) {
        let length = name_length(rest);
        if length > 0 && &rest[..length] != "#" {
            let name = &rest[..length];
            let word = WORDS.iter().find(|word| **word == name);
            let kind = word.map_or_else(|| Kind::Name(name.into()), |word| Kind::Word(word));
            return Ok((kind, length));
        }
    }
    SIGNS
        .iter()
        .find(|sign| rest.starts_with(**sign))
        .map(|sign| (Kind::Sign(sign), sign.len()))
        .ok_or_else(|| Fault::syntax(at, source, "неожиданный знак", "unexpected character"))
}

fn is_start(letter: char) -> bool {
    letter.is_alphabetic() || letter == '_'
}

fn is_part(letter: char) -> bool {
    letter.is_alphanumeric() || letter == '_' || is_mark(letter)
}

/// Соединительные и надстрочные знаки внутри имён.
fn is_mark(letter: char) -> bool {
    matches!(letter, '\u{300}'..='\u{36f}' | '\u{203f}' | '\u{2040}')
}

fn name_length(rest: &str) -> usize {
    let mut at = usize::from(rest.starts_with('#'));
    loop {
        let part: usize = rest[at..]
            .chars()
            .take_while(|letter| is_part(*letter))
            .map(char::len_utf8)
            .sum();
        at += part;
        // Точка продолжает имя, только если за ней стоит новая часть. Она
        // может начинаться с цифры: `BinaryFormat.7BitEncodedSignedInteger`.
        let follows = rest[at..]
            .strip_prefix('.')
            .is_some_and(|rest| part > 0 && rest.starts_with(is_part));
        if !follows {
            return at;
        }
        at += 1;
    }
}

fn number(rest: &str) -> Option<(Kind, usize)> {
    if let Some(hex) = rest.strip_prefix("0x").or_else(|| rest.strip_prefix("0X")) {
        let length = hex.chars().take_while(char::is_ascii_hexdigit).count();
        let value = u64::from_str_radix(&hex[..length], 16).ok()?;
        return Some((Kind::Number(value as f64), length + 2));
    }
    let bytes = rest.as_bytes();
    let digits = |mut at: usize| {
        while bytes.get(at).is_some_and(u8::is_ascii_digit) {
            at += 1;
        }
        at
    };
    let mut at = digits(0);
    // `1..5` — диапазон списка, а не дробь.
    if bytes.get(at) == Some(&b'.') && bytes.get(at + 1).is_some_and(u8::is_ascii_digit) {
        at = digits(at + 1);
    }
    if matches!(bytes.get(at), Some(b'e' | b'E')) {
        let signed = at + 1 + usize::from(matches!(bytes.get(at + 1), Some(b'+' | b'-')));
        let end = digits(signed);
        if end > signed {
            at = end;
        }
    }
    Some((Kind::Number(rest[..at].parse().ok()?), at))
}

/// Строка вместе с кавычками. Возвращает содержимое и длину записи.
fn text(rest: &str, at: usize, source: &str) -> Result<(String, usize), Fault> {
    let mut output = String::new();
    let mut position = 1;
    loop {
        let tail = &rest[position..];
        let Some(letter) = tail.chars().next() else {
            return Err(Fault::syntax(
                at,
                source,
                "текст в кавычках не закрыт",
                "the text literal is not closed",
            ));
        };
        if letter == '"' {
            if !tail[1..].starts_with('"') {
                return Ok((output, position + 1));
            }
            output.push('"');
            position += 2;
        } else if let Some(escape) = tail.strip_prefix("#(") {
            let end = escape.find(')').ok_or_else(|| wrong_escape(at, source))?;
            for code in escape[..end].split(',') {
                output.push(escaped(code.trim()).ok_or_else(|| wrong_escape(at, source))?);
            }
            position += end + 3;
        } else {
            output.push(letter);
            position += letter.len_utf8();
        }
    }
}

fn wrong_escape(at: usize, source: &str) -> Fault {
    Fault::syntax(
        at,
        source,
        "неизвестная последовательность #(…)",
        "unknown #(…) escape sequence",
    )
}

fn escaped(code: &str) -> Option<char> {
    match code {
        "cr" => Some('\r'),
        "lf" => Some('\n'),
        "tab" => Some('\t'),
        "#" => Some('#'),
        _ if matches!(code.len(), 4 | 8) => char::from_u32(u32::from_str_radix(code, 16).ok()?),
        _ => None,
    }
}

/// Имя запроса или шага так, как его записывают в тексте M.
pub fn quote_name(name: &str) -> String {
    let is_plain = name.starts_with(is_start)
        && name_length(name) == name.len()
        && !WORDS.contains(&name)
        && !matches!(name, "section" | "shared");
    if is_plain {
        name.to_owned()
    } else {
        format!("#{}", quote_text(name))
    }
}

pub(crate) fn quote_text(text: &str) -> String {
    let mut output = String::with_capacity(text.len() + 2);
    output.push('"');
    for (at, letter) in text.char_indices() {
        match letter {
            '"' => output.push_str("\"\""),
            '\r' => output.push_str("#(cr)"),
            '\n' => output.push_str("#(lf)"),
            '\t' => output.push_str("#(tab)"),
            '#' if text[at + 1..].starts_with('(') => output.push_str("#(#)"),
            _ => output.push(letter),
        }
    }
    output.push('"');
    output
}
