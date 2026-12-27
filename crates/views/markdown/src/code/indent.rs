//! Отступы кода. Одна клавиша создаёт одну отменяемую операцию, в том числе
//! когда каретка находится между двумя скобками.
use crate::lines::Lines;
use ro_i18n::Phrase;
use ro_markdown::{CodeLanguage as Lang, MarkdownTransaction, Operation, Selection, Source, code};
use ro_view_kit::code::{Indent, opposite};
use std::ops::Range;

fn leading(text: &str) -> &str {
    &text[..text.len() - text.trim_start_matches([' ', '\t']).len()]
}

fn opener(prefix: &str, lang: Lang, mut state: code::State) -> Option<u8> {
    let mut last = "";
    code::scan(prefix, lang, &mut state, |span, kind| {
        let part = prefix[span].trim_end();
        if !part.is_empty() && kind != code::Kind::Comment {
            last = if kind == code::Kind::Code { part } else { "" };
        }
    });
    let ch = *last.as_bytes().last()?;
    if matches!(ch, b'(' | b'[' | b'{') {
        return Some(ch);
    }
    let word = last.split_whitespace().next_back()?;
    match lang {
        Lang::Python | Lang::Yaml if ch == b':' => Some(ch),
        Lang::Shell if matches!(word, "do" | "then" | "else" | "in") => Some(ch),
        Lang::Sql
            if ["begin", "then", "else", "case"]
                .iter()
                .any(|w| word.eq_ignore_ascii_case(w)) =>
        {
            Some(ch)
        }
        _ => None,
    }
}

pub(crate) fn enter(
    source: &Source,
    selection: &Selection,
    line: Range<usize>,
    step: Indent,
    state: code::State,
) -> MarkdownTransaction {
    let ro_markdown::Syntax::Code(lang) = source.syntax() else {
        return source.insert_text(selection, "\n");
    };
    let range = selection.range();
    let prefix = &source.text()[line.start..range.start.clamp(line.start, line.end)];
    let base = leading(prefix);
    let mut next = format!("\n{base}");
    if let Some(ch) = opener(prefix, lang, state) {
        next.push_str(step.step());
        if range.end <= line.end
            && let Some(close) = opposite(ch)
        {
            let tail = &source.text()[range.end..line.end];
            let skip = leading(tail).len();
            if tail.as_bytes().get(skip) == Some(&close) {
                let head = range.start + source.line_ending().as_str().len() + next.len() - 1;
                return source
                    .replace(range.start..range.end + skip, &format!("{next}\n{base}"))
                    .select(Selection::caret(head));
            }
        }
    }
    source.insert_text(selection, &next)
}

fn less(prefix: &str, indent: Indent) -> usize {
    if prefix.ends_with('\t') {
        return 1;
    }
    let spaces = prefix.len() - prefix.trim_end_matches(' ').len();
    if spaces == 0 {
        return 0;
    }
    (spaces - 1) % indent.width() + 1
}

impl Lines {
    pub fn tab(
        &self,
        source: &Source,
        selection: Selection,
        step: Indent,
        back: bool,
    ) -> MarkdownTransaction {
        let text = source.text();
        let range = selection.range();
        let first = self.line_of(range.start);
        // Выделение до начала следующей строки не захватывает её.
        let last = self.line_of(range.end.saturating_sub(1).max(range.start));
        if !back && range.is_empty() {
            let before = &text[self.range(first).start..range.start];
            let width = before.rsplit('\t').next().unwrap_or("").chars().count();
            let skip = width % step.step().len();
            return source.insert_text(&selection, &step.step()[skip..]);
        }
        let range = self.range(first).start..self.range(last).end;
        let start = range.start;
        let places = [selection.anchor - start, selection.head - start];
        let (with, [anchor, head]) =
            ro_view_kit::code::shift(&text[range.clone()], places, back, step);
        let label = Phrase::new("Отступ", "Indent");
        if text[range.clone()] == with {
            return MarkdownTransaction::new(label, Vec::new());
        }
        MarkdownTransaction::single(label, Operation { range, with }).select(Selection {
            anchor: start + anchor,
            head: start + head,
        })
    }
    pub fn dedent(
        &self,
        source: &Source,
        selection: Selection,
        step: Indent,
        closing: Option<u8>,
    ) -> Option<MarkdownTransaction> {
        if selection.head != selection.anchor {
            return None;
        }
        let at = selection.head;
        let line = self.line_of(at);
        let start = self.range(line).start;
        let prefix = &source.text()[start..at];
        if prefix.is_empty() || prefix != leading(prefix) {
            return None;
        }
        if let Some(close) = closing {
            if self.code_state(line) != code::State::Plain {
                return None;
            }
            let other = self.match_closing(at, close)?;
            let target = leading(&source.text()[self.range(self.line_of(other))]);
            if target.len() >= prefix.len() {
                return None;
            }
            return Some(source.replace(start..at, &format!("{target}{}", char::from(close))));
        }
        Some(source.replace(at - less(prefix, step)..at, ""))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ro_markdown::{MarkdownSession, Syntax};

    #[test]
    fn opening_tokens_ignore_literals_and_trailing_comments() {
        for (lang, src, opens) in [
            (Lang::Python, "if x: # comment", true),
            (Lang::Python, "# if x:", false),
            (Lang::Rust, "    if x { // }", true),
            (Lang::Python, "\"\"\"test:", false),
            (Lang::Yaml, "root:", true),
            (Lang::Shell, "if test; then", true),
            (Lang::Sql, "BEGIN", true),
        ] {
            assert_eq!(
                opener(src, lang, code::State::Plain).is_some(),
                opens,
                "{src}"
            );
        }
        assert_eq!(opener("if x {", Lang::C, code::State::Block(1)), None);
    }

    #[test]
    fn enter_inside_pair_splits_once_and_preserves_crlf() {
        let text = "а\r\n  f(  )";
        let src = Source::new(text).with_syntax(Syntax::Code(Lang::Python));
        let at = text.find('(').unwrap() + 1;
        let mut s = MarkdownSession::new(src);
        let edit = enter(
            s.model(),
            &Selection::caret(at),
            4..text.len(),
            Indent::Two,
            code::State::Plain,
        );
        s.commit(edit).unwrap();
        assert_eq!(s.model().text(), "а\r\n  f(\r\n    \r\n  )");
        assert_eq!(s.selection().head, at + 6);
        s.undo();
        assert_eq!(s.model().text(), text);
    }

    #[test]
    fn shift_reverse_selection_preserves_end_and_skips_empty_lines() {
        let text = "- а\r\n\r\n  б\r\nв";
        let mut s = MarkdownSession::new(Source::new(text).with_syntax(Syntax::Code(Lang::Yaml)));
        let mut l = Lines::default();
        l.language = Some(Lang::Yaml);
        let selection = Selection {
            head: 0,
            anchor: text.find('в').unwrap(),
        };
        s.select(selection);
        for back in [false, true] {
            l.update(s.model().text(), 80, 20., false);
            s.commit(l.tab(s.model(), *s.selection(), Indent::Four, back))
                .unwrap();
            assert!(s.selection().head < s.selection().anchor);
            assert!(s.model().text().ends_with("\r\nв"));
            if !back {
                assert_eq!(s.model().text(), "    - а\r\n\r\n      б\r\nв");
            }
        }
        assert_eq!(s.model().text(), text);
        assert_eq!(*s.selection(), selection);
    }
}
