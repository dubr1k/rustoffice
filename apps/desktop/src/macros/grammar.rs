//! Раскраска, правописание и отступы кода VBA.

use std::collections::HashMap;
use std::ops::Range;

use ro_basic::TokenKind;
use ro_code_view::{Grammar, Span, Tone};
use ro_macros::Project;

pub(super) const GRAMMAR: Grammar = Grammar {
    spans,
    prose,
    opens,
    blocks,
};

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

/// Апостроф и Rem принадлежат синтаксису. Кавычки внутри сообщения
/// оставляем удвоенными, чтобы места ошибок совпадали с исходником.
fn prose(code: &str, span: &Span) -> Option<Range<usize>> {
    let range = span.range.clone();
    let source = code.get(range.clone())?;
    match span.tone {
        Tone::Comment => {
            let prefix = if source.starts_with('\'') { 1 } else { 3 };
            Some(range.start + prefix..range.end)
        }
        Tone::Text => {
            let body = source.strip_prefix('"')?.strip_suffix('"')?.trim();
            // В строках бывают также формулы, пути и служебные имена.
            if body.is_empty()
                || body.starts_with(['=', '/', '<', '[', '{'])
                || body.contains('\\')
                || body.contains("://")
                || (body.is_ascii()
                    && !body.contains(char::is_whitespace)
                    && !message(&code[..range.start]))
            {
                return None;
            }
            Some(range.start + 1..range.end - 1)
        }
        _ => None,
    }
}

/// У MsgBox и InputBox даже одно короткое слово бывает сообщением.
fn message(before: &str) -> bool {
    let head = before.trim_end_matches(|c: char| c == '(' || c.is_whitespace());
    let name = head
        .rsplit(|c: char| !c.is_alphanumeric() && c != '_')
        .next()
        .unwrap_or_default();
    name.eq_ignore_ascii_case("MsgBox") || name.eq_ignore_ascii_case("InputBox")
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
    starts_block(&words)
}

fn starts_block(words: &[String]) -> bool {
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

/// Закрываем блоки по ключевым словам. В старых модулях VBA отступы
/// часто отсутствуют даже внутри процедур.
fn blocks(text: &str) -> Vec<(usize, usize)> {
    let mut result = Vec::new();
    let mut stack = Vec::<(String, usize)>::new();
    let (mut i, mut seen) = (0, 0);
    let tokens = ro_basic::tokens(text);
    for line in tokens.split(|token| token.kind == TokenKind::LineEnd) {
        let Some(first) = line.first() else { continue };
        i += text[seen..first.range.start].matches('\n').count();
        seen = first.range.start;
        let parts: Vec<String> = line
            .iter()
            .filter(|t| t.kind != TokenKind::Comment)
            .map(|t| text[t.range.clone()].to_ascii_lowercase())
            .collect();
        let mut words = parts.iter().skip_while(|w| {
            matches!(
                w.as_str(),
                "private" | "public" | "global" | "friend" | "static"
            )
        });
        let Some(word) = words.next() else { continue };
        let end = match word.as_str() {
            "end" => words.next().map(String::as_str),
            "endif" => Some("if"),
            "next" => Some("for"),
            "loop" => Some("do"),
            "wend" => Some("while"),
            _ => None,
        };
        if let Some(end) = end {
            if let Some(at) = stack.iter().rposition(|(name, _)| name == end) {
                result.push((stack[at].1, i));
                stack.truncate(at);
            }
        } else if !matches!(word.as_str(), "else" | "elseif" | "case")
            && starts_block(&parts)
            && stack.len() < 4096
        {
            stack.push((word.clone(), i));
        }
    }
    result
}

#[cfg(test)]
mod editing;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fold_vba_without_indentation() {
        let sample = "Public Sub Пример()\r\nIf x Then\r\nFor i = 1 To 2\r\nMsgBox \"End If\"\r\nNext\r\nElse\r\n' End If\r\nEnd If\r\nEnd Sub";
        assert_eq!(blocks(sample), [(2, 4), (1, 7), (0, 8)]);
    }

    #[test]
    fn vba_proof_uses_comment_and_message_tokens_only() {
        let code = concat!(
            "Sub Recieve()\n",
            "    Dim превет As String: rEm Малоко _\n",
            "        и превет\n",
            "    MsgBox \"Say \"\"teh letter\"\"\" 'recieve\n",
            "    MsgBox \"Превет\"\n",
            "    x = InputBox(\"teh\")\n",
            "    Range(\"A1\").Formula = \"=IF(A1, teh, 0)\"\n",
            "    path = \"C:\\teh letter\\file.txt\"\n",
            "    Set x = CreateObject(\"recieve\")\n",
            "    MsgBox \"teh unclosed\n",
            "End Sub",
        );
        let body: Vec<_> = (GRAMMAR.spans)(code)
            .iter()
            .filter_map(|span| (GRAMMAR.prose)(code, span))
            .map(|range| &code[range])
            .collect();
        assert_eq!(
            body,
            [
                " Малоко _\n        и превет",
                "Say \"\"teh letter\"\"",
                "recieve",
                "Превет",
                "teh",
            ]
        );
    }

    #[test]
    fn vba_waves_follow_the_switch_and_dictionary_without_editing_code() {
        use egui::{Context, Id, Shape};
        use ro_code_view::{CodeView, Marks};
        use ro_i18n::Language;
        use ro_view_kit::Kit;

        ro_spelling::Speller::shared();
        let ctx = Context::default();
        let mut kit = Kit::without_fonts(Language::Russian);
        // Курсор основного документа не должен скрыть ошибку в макросе.
        kit.proof.unfinished = Some("превет".to_owned());
        let mut view = CodeView::default();
        let original = "Dim recieve As String 'превет\nMsgBox \"teh letter\"";
        let mut code = original.to_owned();
        let mut waves = |kit: &Kit| {
            let mut output = ctx.run_ui(Default::default(), |ui| {
                view.edit(
                    ui,
                    kit,
                    Id::unique("vba-proof"),
                    &mut code,
                    &GRAMMAR,
                    &Marks::default(),
                );
            });
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter(|s| matches!(&s.shape, Shape::Path(_)))
                .count()
        };
        let plain = waves(&kit);
        kit.proof.is_on = true;
        assert_eq!(waves(&kit), plain + 2);
        kit.proof.is_on = false;
        assert_eq!(waves(&kit), plain);
        kit.proof.is_on = true;
        kit.proof.learn("Превет");
        assert_eq!(waves(&kit), plain + 1);
        kit.proof.skip("teh");
        assert_eq!(waves(&kit), plain);
        assert_eq!(code, original);
    }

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
