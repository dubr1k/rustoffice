//! Раскраска и отступы кода VBA.

use std::collections::HashMap;

use ro_basic::TokenKind;
use ro_code_view::{Grammar, Span, Tone};
use ro_macros::Project;

pub(super) const GRAMMAR: Grammar = Grammar { spans, opens };

fn spans(code: &str) -> Vec<Span> {
    let tokens = ro_basic::tokens(code).into_iter();
    let spans = tokens.filter_map(|token| {
        let tone = match token.kind {
            TokenKind::Word if ro_basic::is_keyword(&code[token.range.clone()]) => Tone::Keyword,
            TokenKind::Number | TokenKind::Date => Tone::Number,
            TokenKind::Text => Tone::Text,
            TokenKind::Comment => Tone::Comment,
            TokenKind::Directive => Tone::Command,
            TokenKind::Unknown => Tone::Wrong,
            _ => return None,
        };
        Some(Span {
            range: token.range,
            tone,
        })
    });
    spans.collect()
}

/// Как имена написаны в коде. Язык хранит их строчными буквами.
pub(super) fn spelling(project: &Project) -> HashMap<String, String> {
    let mut output = HashMap::new();
    for module in &project.modules {
        for token in ro_basic::tokens(&module.code) {
            if token.kind == TokenKind::Word {
                let word =
                    module.code[token.range].trim_end_matches(['$', '%', '&', '!', '#', '@']);
                let own = output.entry(word.to_lowercase());
                own.or_insert_with(|| word.to_owned());
            }
        }
    }
    output
}

/// Начинает ли строка блок, тело которого пишут с отступом.
fn opens(line: &str) -> bool {
    let tokens = ro_basic::tokens(line).into_iter();
    let words: Vec<String> = tokens
        .filter(|own| !matches!(own.kind, TokenKind::Comment | TokenKind::LineEnd))
        .map(|own| line[own.range].to_lowercase())
        .collect();
    let mut start = words.iter().map(String::as_str).skip_while(|own| {
        let scopes = ["public", "private", "friend", "static", "global"];
        scopes.contains(own)
    });
    // Блок в одну строку: `For i = 1 To 9: x = i: Next`.
    let is_single = words.iter().any(|own| own == ":");
    match start.next() {
        Some("if" | "elseif") => words.last().is_some_and(|own| own == "then"),
        Some("else") => words.len() == 1,
        Some(
            "sub" | "function" | "property" | "for" | "do" | "while" | "with" | "select" | "case"
            | "type" | "enum",
        ) => !is_single,
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_are_recognized() {
        for line in [
            "Public Sub A()",
            "    If x = 1 Then ' проверка",
            "Else",
            "For Each c In Selection",
            "Case 1, 2",
        ] {
            assert!(opens(line), "{line}");
        }
        for line in [
            "",
            "End Sub",
            "If x Then y = 1",
            "Next",
            "For i = 1 To 9: x = i: Next",
            "x = Sub1()",
            "Exit For",
        ] {
            assert!(!opens(line), "{line}");
        }
    }
}
