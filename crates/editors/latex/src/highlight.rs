//! Смысл участков исходника для раскраски.

use std::ops::Range;

use crate::contents::{CITATIONS, level};
use crate::token::TokenKind;
use crate::{Code, bibliography};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Command,
    /// Название раздела.
    Title,
    /// Имя окружения, метки, источника или файла.
    Name,
    Math,
    /// Скобки, `&` и другие служебные знаки.
    Mark,
    Comment,
    /// Код и адреса, в которых команд нет.
    Verbatim,
}

/// Команды, у которых аргумент — имя.
const NAMED: [&str; 24] = [
    "begin",
    "end",
    "label",
    "ref",
    "eqref",
    "pageref",
    "autoref",
    "nameref",
    "cref",
    "Cref",
    "vref",
    "input",
    "include",
    "subfile",
    "includegraphics",
    "bibliography",
    "bibliographystyle",
    "addbibresource",
    "documentclass",
    "usepackage",
    "RequirePackage",
    "bibitem",
    "graphicspath",
    "lstinputlisting",
];

/// Окружения, содержимое которых — формула.
pub(crate) const FORMULAS: [&str; 16] = [
    "equation",
    "equation*",
    "align",
    "align*",
    "gather",
    "gather*",
    "multline",
    "multline*",
    "flalign",
    "flalign*",
    "alignat",
    "alignat*",
    "eqnarray",
    "eqnarray*",
    "math",
    "displaymath",
];

/// Участки по порядку, без пересечений. Обычного текста в списке нет.
pub fn highlight(text: &str) -> Vec<(Range<usize>, Tone)> {
    if bibliography::is_bibliography(text) {
        return listed(text);
    }
    let code = Code::new(text);
    let mut output = Vec::new();
    // Знак, до которого действует смысл аргумента.
    let mut argument: Option<(usize, Tone)> = None;
    let mut formula: Option<&str> = None;
    for (index, token) in code.tokens().iter().enumerate() {
        if argument.is_some_and(|(end, _)| index >= end) {
            argument = None;
        }
        let inner = argument.map(|(_, tone)| tone);
        let plain = inner.or(formula.map(|_| Tone::Math));
        let tone = match token.kind {
            TokenKind::Command => {
                let name = code.command(index).unwrap_or_default();
                let (_, next) = code.star(index + 1);
                let mut next = next;
                while let Some((_, after)) = code.option(next) {
                    next = after;
                }
                let group = code.group(next);
                if let Some((own, _)) = &group {
                    let tone = if level(name).is_some() {
                        Some(Tone::Title)
                    } else if NAMED.contains(&name) || CITATIONS.contains(&name) {
                        Some(Tone::Name)
                    } else {
                        None
                    };
                    if let Some(tone) = tone {
                        argument = Some((own.end, tone));
                    }
                    let own = code.slice(own.clone()).trim();
                    match name {
                        "begin" if FORMULAS.contains(&own) => formula = Some("end"),
                        "end" if FORMULAS.contains(&own) => formula = None,
                        _ => {}
                    }
                }
                Some(Tone::Command)
            }
            TokenKind::Symbol => {
                match code.word(index) {
                    "\\[" => formula = Some("\\]"),
                    "\\(" => formula = Some("\\)"),
                    own if formula == Some(own) => formula = None,
                    _ => {}
                }
                Some(Tone::Command)
            }
            TokenKind::Dollar | TokenKind::DoubleDollar => {
                let own = code.word(index);
                formula = match formula {
                    Some(close) if close == own => None,
                    Some(close) => Some(close),
                    None => Some(own),
                };
                Some(Tone::Math)
            }
            TokenKind::Paragraph => {
                if formula != Some("end") {
                    formula = None;
                }
                None
            }
            TokenKind::Open | TokenKind::Close | TokenKind::Ampersand | TokenKind::Parameter => {
                Some(Tone::Mark)
            }
            TokenKind::Tie => Some(plain.unwrap_or(Tone::Mark)),
            TokenKind::Comment => Some(Tone::Comment),
            TokenKind::Verbatim => Some(Tone::Verbatim),
            TokenKind::Blank => None,
            _ => plain,
        };
        if let Some(tone) = tone {
            push(&mut output, token.range.clone(), tone);
        }
    }
    output
}

fn push(output: &mut Vec<(Range<usize>, Tone)>, range: Range<usize>, tone: Tone) {
    if range.is_empty() {
        return;
    }
    match output.last_mut() {
        Some((last, own)) if *own == tone && last.end == range.start => last.end = range.end,
        _ => output.push((range, tone)),
    }
}

/// Список литературы: вид записи, ключ, имена полей.
fn listed(text: &str) -> Vec<(Range<usize>, Tone)> {
    let mut output = Vec::new();
    let mut start = 0;
    for line in text.split_inclusive('\n') {
        let body = line.trim_start();
        let at = start + line.len() - body.len();
        start += line.len();
        if body.starts_with('%') {
            push(&mut output, at..at + body.trim_end().len(), Tone::Comment);
        } else if body.starts_with('@') {
            let name = body.find(['{', '(']).unwrap_or(body.len());
            push(&mut output, at..at + name, Tone::Command);
            let key = body.find(',').unwrap_or(body.trim_end().len());
            if name + 1 < key {
                push(&mut output, at + name + 1..at + key, Tone::Name);
            }
        } else if let Some(name) = body.find('=') {
            let is_name = |one: char| one.is_alphanumeric() || "-_ ".contains(one);
            if body[..name].chars().all(is_name) {
                push(&mut output, at..at + name, Tone::Title);
            }
        }
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spans_follow_each_other() {
        let text = "\\section{Тема $x$} % нет\n$a_1$ \\[b\\] c \\ref{d}\n@{";
        let spans = highlight(text);
        let is_sorted = spans.windows(2).all(|two| two[0].0.end <= two[1].0.start);
        assert!(is_sorted, "{spans:?}");
        let tone = |word: &str| {
            let at = text.find(word).unwrap();
            let found = spans.iter().find(|(range, _)| range.contains(&at));
            found.map(|(_, tone)| *tone)
        };
        assert_eq!(tone("Тема"), Some(Tone::Title));
        assert_eq!(tone("% нет"), Some(Tone::Comment));
        assert_eq!(tone("a_1"), Some(Tone::Math));
        assert_eq!(tone("b\\]"), Some(Tone::Math));
        assert_eq!(tone("d}"), Some(Tone::Name));
        assert_eq!(tone("c \\"), None);
    }
}
