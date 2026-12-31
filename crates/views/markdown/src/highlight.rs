//! Подсветка знаков разметки в строке исходника. Разбор приблизительный: он
//! влияет только на цвет, предпросмотр строит настоящий разборщик.

use std::ops::Range;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub(crate) enum Fence {
    #[default]
    Outside,
    /// Строка с ограждением или чертой метаданных.
    Edge,
    /// Глубина цитаты, в которой начался блок.
    Inside(usize),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Tone {
    Plain,
    Heading,
    /// Служебные знаки.
    Mark,
    Code,
    Link,
    Quote,
    Html,
}

pub(crate) type BlockState = Option<(char, usize, usize)>;

#[cfg(test)]
fn fences(text: &str) -> Vec<Fence> {
    let mut state = None;
    text.split('\n')
        .enumerate()
        .map(|(number, line)| fence(line, number, &mut state))
        .collect()
}

pub(crate) fn fence(line: &str, number: usize, open: &mut BlockState) -> Fence {
    let line = line.trim_end_matches('\r');
    if number == 0 && line == "---" {
        *open = Some(('-', 3, 0));
        return Fence::Edge;
    }
    let limit = open.map_or(usize::MAX, |(_, _, depth)| depth);
    let (_, end, depth) = crate::lists::quotes(line, limit);
    if depth < limit {
        *open = None;
    }
    let line = &line[end..];
    let body = line.trim_start_matches(' ');
    let symbol = body
        .chars()
        .next()
        .filter(|symbol| matches!(symbol, '`' | '~' | '-'));
    let length = symbol.map_or(0, |symbol| {
        body.len() - body.trim_start_matches(symbol).len()
    });
    match (*open, symbol) {
        (Some((mark, size, _)), Some(symbol)) if mark == symbol => {
            let is_end =
                length >= size && line.len() - body.len() < 4 && body[length..].trim().is_empty();
            if is_end && (mark != '-' || line == "---") {
                *open = None;
                return Fence::Edge;
            }
            Fence::Inside(depth)
        }
        (Some(_), _) => Fence::Inside(depth),
        (None, Some(symbol @ ('`' | '~'))) if length >= 3 && line.len() - body.len() < 4 => {
            // В строке с обратными апострофами это код внутри текста.
            if symbol == '`' && body[length..].contains('`') {
                return Fence::Outside;
            }
            *open = Some((symbol, length, depth));
            Fence::Edge
        }
        _ => Fence::Outside,
    }
}

/// Непересекающиеся участки строки по порядку.
pub(crate) fn spans(line: &str, fence: Fence) -> Vec<(Range<usize>, Tone)> {
    match fence {
        Fence::Edge => return whole(line, Tone::Mark),
        Fence::Inside(_) => return whole(line, Tone::Code),
        Fence::Outside => {}
    }
    let mut output = Vec::new();
    let indent = line.len() - line.trim_start().len();
    let body = &line[indent..];
    let marks = body.len() - body.trim_start_matches('#').len();
    if (1..=6).contains(&marks) && (body.len() == marks || body[marks..].starts_with([' ', '\t'])) {
        push(&mut output, 0..indent + marks, Tone::Mark);
        push(&mut output, indent + marks..line.len(), Tone::Heading);
        return output;
    }
    let mut start = 0;
    let mut base = Tone::Plain;
    if body.starts_with('>') {
        base = Tone::Quote;
        start = indent + 1;
    } else if let Some(mark) = crate::lists::marker(body) {
        start = indent + mark.len();
    } else if body.len() >= 3 && is_rule(body) {
        return whole(line, Tone::Mark);
    }
    push(&mut output, 0..start, Tone::Mark);
    inline(line, start, base, &mut output);
    output
}

fn is_rule(body: &str) -> bool {
    let clean = |symbol: char| {
        let count = body.chars().filter(|c| *c == symbol).count();
        count >= 3 && body.chars().all(|c| c == symbol || c.is_whitespace())
    };
    clean('-') || clean('*') || clean('_') || body.starts_with("===") && clean('=')
}

fn whole(line: &str, tone: Tone) -> Vec<(Range<usize>, Tone)> {
    let mut output = Vec::new();
    push(&mut output, 0..line.len(), tone);
    output
}

fn push(output: &mut Vec<(Range<usize>, Tone)>, range: Range<usize>, tone: Tone) {
    if !range.is_empty() {
        output.push((range, tone));
    }
}

fn inline(line: &str, start: usize, base: Tone, output: &mut Vec<(Range<usize>, Tone)>) {
    let bytes = line.as_bytes();
    let (mut at, mut plain) = (start, start);
    while at < bytes.len() {
        let rest = &line[at..];
        let found = match bytes[at] {
            b'\\' => {
                // Экранированный знак пропускается вместе со следующим.
                at += 1 + rest[1..].chars().next().map_or(0, char::len_utf8);
                continue;
            }
            b'`' => {
                let size = rest.len() - rest.trim_start_matches('`').len();
                let ticks = &rest[..size];
                let end = rest[size..].find(ticks).map(|end| size + end + size);
                Some((end.unwrap_or(size), Tone::Code))
            }
            b'*' | b'_' | b'~' => {
                let symbol = char::from(bytes[at]);
                let size = rest.len() - rest.trim_start_matches(symbol).len();
                let is_inside = |text: &str, last: bool| {
                    let symbol = if last {
                        text.chars().next_back()
                    } else {
                        text.chars().next()
                    };
                    symbol.is_some_and(char::is_alphanumeric)
                };
                let in_word = symbol == '_'
                    && is_inside(&line[..at], true)
                    && is_inside(&rest[size..], false);
                (!in_word).then_some((size, Tone::Mark))
            }
            b'[' | b'!' => link(rest).map(|size| (size, Tone::Link)),
            b'<' => {
                let is_tag =
                    rest[1..].starts_with(|c: char| c.is_ascii_alphabetic() || "/!".contains(c));
                let end = rest.find('>').filter(|_| is_tag);
                end.map(|end| (end + 1, Tone::Html))
            }
            _ => None,
        };
        match found {
            Some((size, tone)) => {
                push(output, plain..at, base);
                push(output, at..at + size, tone);
                at += size;
                plain = at;
            }
            None => at += rest.chars().next().map_or(1, char::len_utf8),
        }
    }
    push(output, plain..line.len(), base);
}

/// Длина ссылки или рисунка вместе с адресом.
fn link(rest: &str) -> Option<usize> {
    let open = usize::from(rest.starts_with('!'));
    let label = rest[open..].strip_prefix('[')?;
    let end = open + 1 + label.find(']')?;
    let after = &rest[end + 1..];
    let close = match after.chars().next() {
        Some('(') => after.find(')'),
        Some('[') => after.find(']'),
        _ => None,
    };
    close.map(|close| end + 1 + close + 1)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tones(line: &str) -> Vec<(&str, Tone)> {
        let spans = spans(line, Fence::Outside);
        // Участки покрывают строку целиком и по порядку.
        let covered: String = spans
            .iter()
            .map(|(range, _)| &line[range.clone()])
            .collect();
        assert_eq!(covered, line);
        spans
            .into_iter()
            .map(|(range, tone)| (&line[range], tone))
            .collect()
    }

    #[test]
    fn marks_are_told_from_text() {
        assert_eq!(
            tones("## Итоги"),
            [("##", Tone::Mark), (" Итоги", Tone::Heading)]
        );
        assert_eq!(tones("#хештег"), [("#хештег", Tone::Plain)]);
        assert_eq!(
            tones("- [x] `код` и **жирный**"),
            [
                ("- [x] ", Tone::Mark),
                ("`код`", Tone::Code),
                (" и ", Tone::Plain),
                ("**", Tone::Mark),
                ("жирный", Tone::Plain),
                ("**", Tone::Mark),
            ]
        );
        assert_eq!(
            tones("см. [сайт](https://example.com), snake_case"),
            [
                ("см. ", Tone::Plain),
                ("[сайт](https://example.com)", Tone::Link),
                (", snake_case", Tone::Plain),
            ]
        );
        assert_eq!(tones("\\*нет\\*"), [("\\*нет\\*", Tone::Plain)]);
        for odd in ["`", "[", "![", "<", "\\", "***", "> ", "[а](", "é\\é"] {
            tones(odd);
        }
    }

    #[test]
    fn code_blocks_hide_markup() {
        use Fence::{Edge, Inside, Outside};
        let text = "---\ntitle: a\n---\n# a\n```rust\n# b\n~~~\n```\n`a` ```b```\n";
        let expected = [
            Edge,
            Inside(0),
            Edge,
            Outside,
            Edge,
            Inside(0),
            Inside(0),
            Edge,
            Outside,
            Outside,
        ];
        assert_eq!(fences(text), expected);
        assert_eq!(
            fences("> > ~~~\n> > > ~~~\n> >     ~~~\n> > ~~~\n> ~~~\n- текст"),
            [Edge, Inside(2), Inside(2), Edge, Edge, Outside]
        );
    }
}
