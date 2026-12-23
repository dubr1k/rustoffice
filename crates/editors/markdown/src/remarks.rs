//! Комментарии HTML. В готовом виде заметки их не видно, а в файле они есть.

use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};
use ro_source::Source;

use crate::preview::options;

/// Комментарии `<!-- … -->` по порядку. Примеры внутри кода не считаются.
pub fn remarks(source: &Source) -> Vec<Range<usize>> {
    let text = source.text();
    let mut output = Vec::new();
    for (event, range) in Parser::new_ext(text, options()).into_offset_iter() {
        if matches!(event, Event::Start(Tag::HtmlBlock) | Event::InlineHtml(_)) {
            find(text, range, &mut output);
        }
    }
    output
}

fn find(text: &str, range: Range<usize>, output: &mut Vec<Range<usize>>) {
    let mut at = range.start;
    while let Some(start) = text[at..range.end].find("<!--") {
        let start = at + start;
        // Незакрытый комментарий прячет всё до конца блока.
        let end = text[start..range.end].find("-->");
        at = end.map_or(range.end, |end| start + end + "-->".len());
        output.push(start..at);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn remarks_are_found_outside_code() {
        let text =
            "a <!-- one --> b `<!-- no -->`\n\n<!-- two\nlines -->\n\n```\n<!-- no -->\n```\n";
        let source = Source::new(text);
        let found: Vec<&str> = remarks(&source).into_iter().map(|at| &text[at]).collect();
        assert_eq!(found, ["<!-- one -->", "<!-- two\nlines -->"]);
    }
}
