//! Лексемы XPath.

use crate::XPathError;

#[derive(Debug, Clone, PartialEq)]
pub enum Token {
    Number(f64),
    Text(String),
    /// Имя, возможно с префиксом: `p:q`, `p:*`.
    Name(String),
    /// `*` как проверка имени.
    Star,
    Variable,
    /// Знаки, скобки и операторы, в том числе `and`, `or`, `div`, `mod`.
    Sign(&'static str),
}

const SIGNS: [&str; 22] = [
    "::", "//", "..", "!=", "<=", ">=", "(", ")", "[", "]", ".", "@", ",", "/", "|", "+", "-", "=",
    "<", ">", "*", "$",
];
const WORDS: [&str; 4] = ["and", "or", "mod", "div"];

fn is_name_start(symbol: char) -> bool {
    symbol.is_alphabetic() || symbol == '_'
}

fn is_name(symbol: char) -> bool {
    symbol.is_alphanumeric() || matches!(symbol, '_' | '-' | '.' | '\u{B7}')
}

fn name_length(text: &str) -> usize {
    text.find(|symbol| !is_name(symbol)).unwrap_or(text.len())
}

/// После операнда `*` и слова вроде `div` означают действие, иначе это имена.
fn follows_operand(output: &[Token]) -> bool {
    match output.last() {
        None => false,
        Some(Token::Sign(sign)) => matches!(*sign, ")" | "]" | "." | ".."),
        Some(_) => true,
    }
}

pub fn split(text: &str) -> Result<Vec<Token>, XPathError> {
    let mut output = Vec::new();
    let mut rest = text.trim_start();
    while let Some(first) = rest.chars().next() {
        let after_operand = follows_operand(&output);
        let has_digit = rest.chars().nth(1).is_some_and(|c| c.is_ascii_digit());
        let length;
        if matches!(first, '"' | '\'') {
            let end = rest[1..].find(first).ok_or(XPathError::Syntax)?;
            output.push(Token::Text(rest[1..=end].to_owned()));
            length = end + 2;
        } else if first.is_ascii_digit() || (first == '.' && has_digit) {
            let mut seen_point = false;
            let end = rest.find(|symbol: char| {
                let is_point = symbol == '.' && !seen_point;
                seen_point |= is_point;
                !(symbol.is_ascii_digit() || is_point)
            });
            length = end.unwrap_or(rest.len());
            let number = rest[..length].parse().map_err(|_| XPathError::Syntax)?;
            output.push(Token::Number(number));
        } else if is_name_start(first) {
            let mut end = name_length(rest);
            let word = WORDS.into_iter().find(|word| *word == &rest[..end]);
            if let (true, Some(word)) = (after_operand, word) {
                output.push(Token::Sign(word));
            } else {
                // Одно двоеточие отделяет префикс, два — ось.
                let tail = &rest[end..];
                if tail.starts_with(':') && !tail.starts_with("::") {
                    let local = &tail[1..];
                    end += 1 + match local.chars().next() {
                        Some('*') => 1,
                        Some(symbol) if is_name_start(symbol) => name_length(local),
                        _ => return Err(XPathError::Syntax),
                    };
                }
                output.push(Token::Name(rest[..end].to_owned()));
            }
            length = end;
        } else {
            let sign = SIGNS.into_iter().find(|sign| rest.starts_with(sign));
            let sign = sign.ok_or(XPathError::Syntax)?;
            output.push(match sign {
                "*" if !after_operand => Token::Star,
                "$" => Token::Variable,
                _ => Token::Sign(sign),
            });
            length = sign.len();
        }
        rest = rest[length..].trim_start();
    }
    Ok(output)
}
