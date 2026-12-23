//! Примечания после знака `%`. В готовом документе их нет, а в файле они
//! остаются.

use std::ops::Range;

use ro_source::Source;

use crate::token::TokenKind;
use crate::{Code, bibliography};

/// Текст примечаний без самого знака: он склеивает строки, и без него в
/// документе появились бы лишние пробелы. Служебные строки `!TEX` не считаются.
pub fn remarks(source: &Source) -> Vec<Range<usize>> {
    let text = source.text();
    if bibliography::is_bibliography(text) {
        return Vec::new();
    }
    let code = Code::new(text);
    let tokens = code.tokens().iter();
    let comments = tokens.filter(|token| token.kind == TokenKind::Comment);
    let bodies = comments.map(|token| {
        let own = &text[token.range.clone()];
        let marks = own.len() - own.trim_start_matches('%').len();
        token.range.start + marks..token.range.start + own.trim_end().len().max(marks)
    });
    bodies
        .filter(|body| {
            let own = text[body.clone()].trim_start();
            !own.is_empty() && !own.starts_with("!T")
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mark_of_a_remark_stays() {
        let text = "% !TEX root = a.tex\na% заметка\nb\\% c %\n%% ещё\n";
        let source = Source::new(text);
        let found: Vec<&str> = remarks(&source).into_iter().map(|at| &text[at]).collect();
        assert_eq!(found, [" заметка", " ещё"]);
    }
}
