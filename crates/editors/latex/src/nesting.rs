//! Парность скобок, формул и окружений.

use std::ops::Range;

use crate::token::TokenKind;
use crate::{Code, Problem, ProblemKind};

/// Больше замечаний одного файла человек не разберёт: обычно все они от одной
/// ошибки.
const MOST: usize = 200;

/// Команды, которые заводят другие команды и окружения. Внутри них `\begin` и
/// `\end` стоят порознь.
const DEFINITIONS: [&str; 16] = [
    "newcommand",
    "renewcommand",
    "providecommand",
    "DeclareRobustCommand",
    "NewDocumentCommand",
    "RenewDocumentCommand",
    "DeclareMathOperator",
    "newenvironment",
    "renewenvironment",
    "NewDocumentEnvironment",
    "RenewDocumentEnvironment",
    "def",
    "gdef",
    "edef",
    "AtBeginEnvironment",
    "AtEndEnvironment",
];

enum Open<'a> {
    Group(usize),
    /// Знак, которым формула закрывается, и место начала.
    Math(&'static str, usize),
    Environment(&'a str, Range<usize>),
}

/// Номер знака после определения команды вместе со всеми аргументами.
pub(crate) fn after_definition(code: &Code<'_>, index: usize) -> Option<usize> {
    let name = code.command(index)?;
    if !DEFINITIONS.contains(&name) {
        return None;
    }
    let (_, mut next) = code.star(index + 1);
    next = code.skip(next);
    // `\newcommand\имя{…}` и `\def\имя#1#2{…}`.
    if code.command(next).is_some() {
        next += 1;
        while matches!(
            code.kind(next),
            Some(TokenKind::Parameter | TokenKind::Text | TokenKind::Blank)
        ) {
            next += 1;
        }
    }
    while let Some((_, after)) = code.group(next).or_else(|| code.option(next)) {
        next = after;
    }
    Some(next)
}

pub(crate) fn check(code: &Code<'_>, problems: &mut Vec<Problem>) {
    let mut open: Vec<Open<'_>> = Vec::new();
    let mut found = Vec::new();
    let mut index = 0;
    while let Some(token) = code.tokens().get(index) {
        if found.len() >= MOST {
            break;
        }
        if let Some(next) = after_definition(code, index) {
            index = next.max(index + 1);
            continue;
        }
        let range = token.range.clone();
        match token.kind {
            TokenKind::Open => open.push(Open::Group(index)),
            TokenKind::Close => close_group(code, &mut open, range, &mut found),
            TokenKind::Paragraph => close_math(code, &mut open, &mut found),
            TokenKind::Dollar => dollar(code, &mut open, "$", index, &mut found),
            TokenKind::DoubleDollar => match open.last() {
                // Одна формула закончилась, следующая началась.
                Some(Open::Math("$", _)) => {
                    open.pop();
                    open.push(Open::Math("$", index));
                }
                _ => dollar(code, &mut open, "$$", index, &mut found),
            },
            TokenKind::Symbol => match code.word(index) {
                "\\[" => open.push(Open::Math("\\]", index)),
                "\\(" => open.push(Open::Math("\\)", index)),
                own @ ("\\]" | "\\)") => {
                    if matches!(open.last(), Some(Open::Math(close, _)) if *close == own) {
                        open.pop();
                    }
                }
                _ => {}
            },
            TokenKind::Command => match code.command(index) {
                Some("begin") => {
                    if let Some((name, next)) = code.group(index + 1) {
                        let end = code.place(name.clone()).end + 1;
                        let place = range.start..end.min(code.text.len());
                        open.push(Open::Environment(code.slice(name).trim(), place));
                        index = next;
                        continue;
                    }
                }
                Some("end") => {
                    if let Some((name, next)) = code.group(index + 1) {
                        let end = code.place(name.clone()).end + 1;
                        let place = range.start..end.min(code.text.len());
                        let name = code.slice(name).trim();
                        close_environment(code, &mut open, name, place, &mut found);
                        if name == "document" {
                            // Дальше LaTeX не читает.
                            open.clear();
                            break;
                        }
                        index = next;
                        continue;
                    }
                }
                _ => {}
            },
            _ => {}
        }
        index += 1;
    }
    while let Some(last) = open.pop() {
        found.push(unclosed(code, last));
    }
    found.truncate(MOST);
    problems.append(&mut found);
}

fn unclosed(code: &Code<'_>, open: Open<'_>) -> Problem {
    let place = |index: usize| code.place(index..index + 1);
    match open {
        Open::Group(index) => Problem {
            kind: ProblemKind::OpenGroup,
            range: place(index),
        },
        Open::Math(_, index) => Problem {
            kind: ProblemKind::OpenMath,
            range: place(index),
        },
        Open::Environment(name, range) => Problem {
            kind: ProblemKind::OpenEnvironment(name.to_owned()),
            range,
        },
    }
}

fn dollar<'a>(
    code: &Code<'a>,
    open: &mut Vec<Open<'a>>,
    mark: &'static str,
    index: usize,
    found: &mut Vec<Problem>,
) {
    match open.last() {
        Some(Open::Math(close, _)) if *close == mark => {
            open.pop();
        }
        // `$$ a $`: формула закрыта не тем знаком.
        Some(Open::Math("$$", _)) => {
            if let Some(last) = open.pop() {
                found.push(unclosed(code, last));
            }
        }
        _ => open.push(Open::Math(mark, index)),
    }
}

/// Пустая строка и конец группы заканчивают формулу, даже если её не закрыли.
fn close_math<'a>(code: &Code<'a>, open: &mut Vec<Open<'a>>, found: &mut Vec<Problem>) {
    while matches!(open.last(), Some(Open::Math(..))) {
        if let Some(last) = open.pop() {
            found.push(unclosed(code, last));
        }
    }
}

fn close_group<'a>(
    code: &Code<'a>,
    open: &mut Vec<Open<'a>>,
    range: Range<usize>,
    found: &mut Vec<Problem>,
) {
    let has_group = open.iter().any(|one| matches!(one, Open::Group(_)));
    if !has_group {
        found.push(Problem {
            kind: ProblemKind::CloseGroup,
            range,
        });
        return;
    }
    while let Some(last) = open.pop() {
        if matches!(last, Open::Group(_)) {
            break;
        }
        found.push(unclosed(code, last));
    }
}

fn close_environment<'a>(
    code: &Code<'a>,
    open: &mut Vec<Open<'a>>,
    name: &str,
    range: Range<usize>,
    found: &mut Vec<Problem>,
) {
    close_math(code, open, found);
    let is_known = |one: &Open<'_>| matches!(one, Open::Environment(own, _) if *own == name);
    if let Some(at) = open.iter().rposition(is_known) {
        // Всё, что открыто внутри, закончилось вместе с окружением.
        while open.len() > at + 1 {
            if let Some(last) = open.pop() {
                found.push(unclosed(code, last));
            }
        }
        open.pop();
        return;
    }
    if let Some(Open::Environment(wanted, _)) = open.last() {
        found.push(Problem {
            kind: ProblemKind::Mismatch {
                wanted: (*wanted).to_owned(),
                found: name.to_owned(),
            },
            range,
        });
        open.pop();
        return;
    }
    found.push(Problem {
        kind: ProblemKind::CloseEnvironment(name.to_owned()),
        range,
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(text: &str) -> Vec<&'static str> {
        let mut problems = Vec::new();
        check(&Code::new(text), &mut problems);
        problems.iter().map(|problem| problem.kind.id()).collect()
    }

    #[test]
    fn pairs_are_checked() {
        let good = r"\begin{a}{x $y$ \(z\)}$a$$b$\end{a}\newenvironment{q}{\begin{b}}{\end{b}}";
        assert!(ids(good).is_empty(), "{:?}", ids(good));
        assert_eq!(ids("a {b"), ["open_group"]);
        assert_eq!(ids("a}"), ["close_group"]);
        assert_eq!(ids("$a\n\nb"), ["open_math"]);
        assert_eq!(ids(r"\begin{a}x\end{b}"), ["mismatched_environment"]);
        assert_eq!(ids(r"\begin{a}\begin{b}x\end{a}"), ["open_environment"]);
        assert_eq!(ids(r"\end{a}"), ["close_environment"]);
    }
}
