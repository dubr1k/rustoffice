//! Продолжение списков и цитат при наборе и изменение отступа пунктов.

use std::ops::Range;

use ro_i18n::Phrase;
use ro_markdown::{MarkdownTransaction, Operation, Selection, Source};

/// Знак пункта вместе с пробелом и отметкой задачи.
pub(crate) fn marker(body: &str) -> Option<&str> {
    let digits = body.len() - body.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let sign = match digits {
        0 if body.starts_with(['-', '*', '+']) => 1,
        1..=9 if body[digits..].starts_with(['.', ')']) => digits + 1,
        _ => return None,
    };
    let rest = &body[sign..];
    if !rest.starts_with([' ', '\t']) {
        return None;
    }
    let mut size = body.len() - rest.trim_start_matches([' ', '\t']).len();
    if let Some(after) = body.get(size + 3..)
        && matches!(&body[size..size + 3], "[ ]" | "[x]" | "[X]")
        && (after.is_empty() || after.starts_with([' ', '\t']))
    {
        size = body.len() - after.trim_start_matches([' ', '\t']).len();
    }
    Some(&body[..size])
}

/// Возвращает позиции до и после последнего знака цитаты и её глубину.
/// Внутри блока кода лишние знаки '>' относятся к самому коду.
pub(crate) fn quotes(line: &str, limit: usize) -> (usize, usize, usize) {
    let (mut last, mut end, mut depth) = (0, 0, 0);
    while depth < limit {
        let body = line[end..].trim_start_matches(' ');
        let start = line.len() - body.len();
        if start - end > 3 || !body.starts_with('>') {
            break;
        }
        last = end;
        end = start + 1 + usize::from(body[1..].starts_with([' ', '\t']));
        depth += 1;
    }
    (last, end, depth)
}

fn next_marker(mark: &str) -> String {
    let digits = mark.len() - mark.trim_start_matches(|c: char| c.is_ascii_digit()).len();
    let next = match mark[..digits].parse::<u32>() {
        Ok(number) if number < 999_999_999 => format!("{:0digits$}{}", number + 1, &mark[digits..]),
        _ => mark.to_owned(),
    };
    next.replace("[x]", "[ ]").replace("[X]", "[ ]")
}

/// Перевод строки. Пункт и цитата продолжаются, пустой пункт заканчивает список.
pub(crate) fn enter(
    source: &Source,
    selection: &Selection,
    line: Range<usize>,
    literal_depth: Option<usize>,
) -> MarkdownTransaction {
    let text = &source.text()[line.clone()];
    let is_inside =
        selection.range().is_empty() && (line.start..=line.end).contains(&selection.head);
    if !is_inside {
        return source.insert_text(selection, "\n");
    }
    let typed = selection.head - line.start;
    let (last, end, _) = quotes(text, literal_depth.unwrap_or(usize::MAX));
    if literal_depth.is_some() {
        return source.insert_text(selection, &format!("\n{}", &text[..end.min(typed)]));
    }
    let body = text[end..].trim_start_matches([' ', '\t']);
    let indent = text.len() - body.len();
    if let Some(mark) = marker(body) {
        if typed < indent + mark.len() {
            return source.insert_text(selection, "\n");
        }
        if body[mark.len()..].trim().is_empty() {
            return source.replace(line, if end == 0 { "" } else { &text[..indent] });
        }
        let prefix = format!("{}{}", &text[..indent], next_marker(mark));
        return source.insert_text(selection, &format!("\n{prefix}"));
    }
    if end > 0 && typed >= end {
        if body.is_empty() {
            return source.replace(line, &text[..last]);
        }
        return source.insert_text(selection, &format!("\n{}", &text[..end]));
    }
    source.insert_text(selection, "\n")
}

/// Сдвигает строки. Пункт получает отступ по ширине своего знака, иначе он
/// не стал бы вложенным.
pub(crate) fn indent(
    source: &Source,
    selection: &Selection,
    lines: &[Range<usize>],
    back: bool,
) -> MarkdownTransaction {
    let text = source.text();
    let mut operations = Vec::new();
    let (mut anchor, mut head) = (selection.anchor, selection.head);
    let mut width = 4;
    // С конца, чтобы прежние смещения оставались верными.
    for line in lines.iter().rev() {
        let content = &text[line.clone()];
        let space = content.len() - content.trim_start_matches(' ').len();
        if content.trim().is_empty() && lines.len() > 1 {
            continue;
        }
        if let Some(mark) = marker(&content[space..]) {
            width = match mark.find(' ') {
                Some(sign) => sign + 1,
                None => 2,
            };
        }
        let (range, with) = match back {
            false => (line.start..line.start, " ".repeat(width)),
            true if content.starts_with('\t') => (line.start..line.start + 1, String::new()),
            true => (line.start..line.start + space.min(width), String::new()),
        };
        for place in [&mut anchor, &mut head] {
            if *place >= range.end {
                *place = *place + with.len() - range.len();
            } else if *place > range.start {
                *place = range.start;
            }
        }
        if !range.is_empty() || !with.is_empty() {
            operations.push(Operation { range, with });
        }
    }
    MarkdownTransaction::new(Phrase::new("Отступ", "Indent"), operations)
        .select(Selection { anchor, head })
}

#[cfg(test)]
mod tests {
    use ro_markdown::MarkdownSession;

    use super::*;

    fn typed(text: &str) -> String {
        let source = Source::new(text);
        let line = text.rfind('\n').map_or(0, |at| at + 1)..text.len();
        let edit = enter(&source, &Selection::caret(text.len()), line, None);
        let mut session = MarkdownSession::new(source);
        session.commit(edit).unwrap();
        session.model().text().to_owned()
    }

    #[test]
    fn enter_continues_lists_and_ends_them() {
        assert_eq!(typed("- раз"), "- раз\n- ");
        assert_eq!(typed("  9. девять"), "  9. девять\n  10. ");
        assert_eq!(typed("- [x] сделано"), "- [x] сделано\n- [ ] ");
        assert_eq!(typed("> цитата"), "> цитата\n> ");
        assert_eq!(typed("- раз\n- "), "- раз\n");
        assert_eq!(typed("обычный"), "обычный\n");
        assert_eq!(typed("-5 градусов"), "-5 градусов\n");
    }

    #[test]
    fn indent_matches_the_marker_and_returns() {
        let text = "1. раз\n2. два\n";
        let source = Source::new(text);
        let lines = [0..text.find('\n').unwrap(), 10..text.len() - 1];
        let all = Selection {
            anchor: 3,
            head: text.len() - 1,
        };
        let mut session = MarkdownSession::new(source);
        session.select(all);
        let edit = indent(session.model(), &all, &lines, false);
        session.commit(edit).unwrap();
        assert_eq!(session.model().text(), "   1. раз\n   2. два\n");
        assert_eq!(session.selection().anchor, 6);
        let now = *session.selection();
        let lines = [0..12, 13..25];
        let edit = indent(session.model(), &now, &lines, true);
        session.commit(edit).unwrap();
        assert_eq!(session.model().text(), text);
        assert_eq!(*session.selection(), all);
    }
}
