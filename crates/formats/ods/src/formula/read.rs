//! Запись OpenFormula в английской записи Excel.

use ro_calc::syntax::{Expr, PrintStyle, print};
use ro_i18n::Language;

use super::{address, names};

/// Открытая скобка.
struct Frame {
    /// Имя функции в OpenFormula. У обычных скобок его нет.
    function: Option<String>,
    is_array: bool,
    /// Где в результате начался аргумент.
    start: usize,
    /// В аргументе есть объединение областей. В Excel его знак — та же запятая,
    /// что между аргументами, поэтому такой аргумент берётся в скобки.
    has_union: bool,
    arguments: usize,
}

impl Frame {
    fn finish(&mut self, output: &mut String) {
        if self.has_union && self.function.is_some() {
            output.insert(self.start, '(');
            output.push(')');
        }
        self.has_union = false;
    }
}

/// Переводит выражение без знака равенства.
pub(super) fn text(source: &str) -> Option<String> {
    let mut output = String::new();
    let mut frames: Vec<Frame> = Vec::new();
    let mut rest = source;
    while let Some(symbol) = rest.chars().next() {
        let next = &rest[symbol.len_utf8()..];
        match symbol {
            '"' => {
                let end = quoted(rest)?;
                output += &rest[..end];
                rest = &rest[end..];
                continue;
            }
            '[' => {
                let end = closing(next)?;
                output += &reference(&next[..end])?;
                rest = &next[end + 1..];
                continue;
            }
            '#' => {
                // `#N/A`, `#DIV/0!`, `#NAME?`
                let is_own =
                    |symbol: char| symbol.is_ascii_alphanumeric() || "/!?_".contains(symbol);
                let end = next.find(|symbol| !is_own(symbol)).unwrap_or(next.len());
                output.push('#');
                output += &next[..end];
                rest = &next[end..];
                continue;
            }
            '(' | '{' => frames.push(Frame {
                function: None,
                is_array: symbol == '{',
                start: output.len() + 1,
                has_union: false,
                arguments: 1,
            }),
            ')' | '}' => {
                let mut frame = frames.pop()?;
                frame.finish(&mut output);
                let function = frame.function.as_deref();
                if function.and_then(names::cumulative) == Some(frame.arguments) {
                    output += ",TRUE";
                }
            }
            ';' => {
                let frame = frames.last_mut()?;
                frame.finish(&mut output);
                frame.arguments += 1;
                output.push(',');
                frame.start = output.len();
                rest = next;
                continue;
            }
            '|' if frames.last().is_some_and(|frame| frame.is_array) => {
                output.push(';');
                rest = next;
                continue;
            }
            '~' => {
                if let Some(frame) = frames.last_mut() {
                    frame.has_union = true;
                }
                output.push(',');
                rest = next;
                continue;
            }
            '!' => {
                output.push(' ');
                rest = next;
                continue;
            }
            _ if symbol.is_whitespace() => {
                // Пробел в Excel пересекает области, а здесь он ничего не значит.
                rest = next;
                continue;
            }
            _ if symbol.is_alphabetic() || symbol == '_' => {
                let is_own = |symbol: char| symbol.is_alphanumeric() || "._\\?".contains(symbol);
                let end = rest.find(|symbol| !is_own(symbol)).unwrap_or(rest.len());
                let name = &rest[..end];
                rest = &rest[end..];
                let Some(after) = rest.trim_start().strip_prefix('(') else {
                    output += name;
                    continue;
                };
                let upper = name.to_uppercase();
                if matches!(upper.as_str(), "TRUE" | "FALSE")
                    && let Some(after) = after.trim_start().strip_prefix(')')
                {
                    output += &upper;
                    rest = after;
                    continue;
                }
                output += &names::to_excel(name);
                output.push('(');
                frames.push(Frame {
                    function: Some(upper),
                    is_array: false,
                    start: output.len(),
                    has_union: false,
                    arguments: 1,
                });
                rest = after;
                continue;
            }
            // Число: точка с цифрой, порядок со знаком.
            _ if symbol.is_ascii_digit() || symbol == '.' => {
                let end = number(rest);
                output += &rest[..end];
                rest = &rest[end..];
                continue;
            }
            _ if "+-*/^&=<>%:@".contains(symbol) => {}
            // Внешний источник или запись другой программы.
            _ => return None,
        }
        output.push(symbol);
        rest = next;
    }
    frames.is_empty().then_some(output)
}

/// Длина строки в кавычках вместе с ними.
fn quoted(text: &str) -> Option<usize> {
    let mut symbols = text.char_indices().skip(1).peekable();
    while let Some((at, symbol)) = symbols.next() {
        if symbol == '"' && symbols.next_if(|(_, next)| *next == '"').is_none() {
            return Some(at + 1);
        }
    }
    None
}

/// Место закрывающей скобки ссылки. В имени листа скобка может стоять в
/// кавычках.
fn closing(text: &str) -> Option<usize> {
    let mut is_quoted = false;
    text.char_indices().find_map(|(at, symbol)| {
        is_quoted ^= symbol == '\'';
        (symbol == ']' && !is_quoted).then_some(at)
    })
}

fn number(text: &str) -> usize {
    let mut last = ' ';
    let end = text.find(|symbol: char| {
        let is_own = symbol.is_ascii_digit()
            || symbol == '.'
            || matches!(symbol, 'e' | 'E') && last != ' '
            || matches!(symbol, '+' | '-') && matches!(last, 'e' | 'E');
        last = symbol;
        !is_own
    });
    end.unwrap_or(text.len()).max(1)
}

fn reference(text: &str) -> Option<String> {
    if text.contains("#REF!") {
        return Some("#REF!".to_owned());
    }
    let reference = address::parse(text)?;
    Some(print(
        &Expr::Reference(reference),
        PrintStyle::display(Language::English),
    ))
}
