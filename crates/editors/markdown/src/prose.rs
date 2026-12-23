//! Текст для читателя: без кода, формул, HTML, адресов и метаданных.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use ro_source::Source;

use crate::preview::options;

/// Участки исходника, которые читатель увидит как обычный текст.
pub fn prose(source: &Source) -> Vec<Range<usize>> {
    let mut output = Vec::new();
    // Открытые блоки и ссылки, внутри которых текста для читателя нет.
    let mut hidden = 0_usize;
    for (event, range) in Parser::new_ext(source.text(), options()).into_offset_iter() {
        match event {
            Event::Start(tag) if is_hidden(&tag) => hidden += 1,
            Event::End(TagEnd::CodeBlock | TagEnd::HtmlBlock | TagEnd::MetadataBlock(_)) => {
                hidden = hidden.saturating_sub(1)
            }
            // Конец ссылки вида не называет: адрес пропускается целиком.
            Event::Text(_) if hidden == 0 && !is_address(source, &range) => output.push(range),
            _ => {}
        }
    }
    output
}

/// Текст ссылки, который сам служит адресом: `<https://…>` и `[[заметка]]`.
fn is_address(source: &Source, range: &Range<usize>) -> bool {
    let text = source.text();
    let before = &text[..range.start];
    let after = &text[range.end..];
    (before.ends_with('<') && after.starts_with('>'))
        || (before.ends_with("[[") && after.starts_with("]]"))
}

/// Разделено ли слово знаками разметки: `**З**аголовок`. Проверять его
/// части по отдельности нельзя.
pub fn is_split(source: &Source, word: &Range<usize>) -> bool {
    const MARKS: [char; 3] = ['*', '_', '~'];
    let text = source.text();
    let before = &text[..word.start];
    let after = &text[word.end..];
    let left = before.trim_end_matches(MARKS);
    let right = after.trim_start_matches(MARKS);
    let is_left = left.len() < before.len() && left.ends_with(char::is_alphanumeric);
    let is_right = right.len() < after.len() && right.starts_with(char::is_alphanumeric);
    is_left || is_right
}

fn is_hidden(tag: &Tag<'_>) -> bool {
    matches!(
        tag,
        Tag::CodeBlock(_) | Tag::HtmlBlock | Tag::MetadataBlock(_)
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_readable_text_is_prose() {
        let text = "---\ntitle: x\n---\n\n# Тема\n\nТекст `code` [ссылка](https://a.b) \
                    <https://c.d> [[note]] $x$\n\n```rs\nlet a;\n```\n";
        let source = Source::new(text);
        let found: Vec<&str> = prose(&source)
            .into_iter()
            .map(|at| text[at].trim())
            .collect();
        let found: Vec<&str> = found.into_iter().filter(|text| !text.is_empty()).collect();
        assert_eq!(found, ["Тема", "Текст", "ссылка"]);
    }

    #[test]
    fn marks_inside_a_word_split_it() {
        let source = Source::new("**З**аголовок и **слово**");
        let place = |word: &str| {
            let at = source.text().find(word).unwrap();
            at..at + word.len()
        };
        assert!(is_split(&source, &place("аголовок")));
        assert!(!is_split(&source, &place("слово")));
    }
}
