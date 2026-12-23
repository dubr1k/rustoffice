//! Счёт мест в тексте так, как его ведёт Word: знак за знаком через весь
//! документ, конец абзаца тоже занимает место.

use ro_basic::Fault;
use ro_writer::{Document, Paragraph, Position};

use super::thing::{Span, Unit};

/// Больше частей текста сразу макрос не получит.
const MAX_PIECES: usize = 1_000_000;

fn size(text: &str) -> usize {
    match text.is_ascii() {
        true => text.len(),
        false => text.chars().count(),
    }
}

/// Байт, с которого начинается знак.
fn byte(text: &str, index: usize) -> usize {
    let mut starts = text.char_indices().map(|(at, _)| at);
    starts.nth(index).unwrap_or(text.len())
}

fn index(document: &Document, at: Position) -> usize {
    document.index_of(at.paragraph).unwrap_or(0)
}

/// Порядковый номер места от начала документа.
pub(crate) fn linear(document: &Document, at: Position) -> usize {
    let at = document.clamp(at);
    let before = &document.paragraphs()[..index(document, at)];
    let whole: usize = before.iter().map(|own| size(own.text()) + 1).sum();
    let own = document.paragraph(at.paragraph);
    whole + own.map_or(0, |own| size(&own.text()[..at.offset]))
}

/// Место по порядковому номеру. За концом документа — его конец.
pub(crate) fn locate(document: &Document, mut at: usize) -> Position {
    for paragraph in document.paragraphs() {
        let size = size(paragraph.text());
        if at <= size {
            return Position::new(paragraph.id, byte(paragraph.text(), at));
        }
        at -= size + 1;
    }
    end(document)
}

pub(super) fn end(document: &Document) -> Position {
    let last = document.paragraphs().last();
    last.map_or_else(Position::default, |own| Position::new(own.id, own.len()))
}

/// Весь документ вместе с последним концом абзаца.
pub(super) fn whole(document: &Document) -> Span {
    let first = document.paragraphs().first();
    Span {
        start: first.map_or_else(Position::default, |own| Position::new(own.id, 0)),
        end: end(document),
        mark: true,
    }
}

/// Отрезок между двумя номерами.
pub(super) fn between(document: &Document, one: usize, two: usize) -> Span {
    let (from, to) = (one.min(two), one.max(two));
    let start = locate(document, from);
    if from == to {
        return Span::caret(start);
    }
    // Место перед концом, чтобы узнать, входит ли в отрезок конец абзаца.
    let last = locate(document, to - 1);
    let is_mark = document
        .paragraph(last.paragraph)
        .is_ok_and(|own| own.len() == last.offset);
    Span {
        start,
        end: if is_mark { last } else { locate(document, to) },
        mark: is_mark,
    }
}

/// Номер конца отрезка.
pub(super) fn linear_end(document: &Document, span: Span) -> usize {
    linear(document, span.end) + usize::from(span.mark)
}

/// Место сразу за отрезком. Конец ячейки и документа не перешагивается.
pub(super) fn after(document: &Document, span: Span) -> Position {
    match span.mark {
        true => following(document, span.end).unwrap_or(span.end),
        false => span.end,
    }
}

/// Начало следующего абзаца того же текста или той же ячейки.
pub(super) fn following(document: &Document, at: Position) -> Option<Position> {
    let paragraphs = document.paragraphs();
    let own = index(document, at);
    let next = paragraphs.get(own + 1)?;
    (next.place == paragraphs[own].place).then(|| Position::new(next.id, 0))
}

pub(super) fn paragraph(own: &Paragraph) -> Span {
    Span {
        start: Position::new(own.id, 0),
        end: Position::new(own.id, own.len()),
        mark: true,
    }
}

/// Номера первого и последнего абзацев отрезка.
pub(super) fn touched(document: &Document, span: Span) -> std::ops::RangeInclusive<usize> {
    index(document, span.start)..=index(document, span.end)
}

/// Начала слов или предложений абзаца.
fn starts(text: &str, unit: Unit) -> Vec<usize> {
    #[derive(PartialEq, Clone, Copy)]
    enum Kind {
        Space,
        Letters,
        Signs,
    }
    let kind = |own: char| match own {
        own if own.is_whitespace() => Kind::Space,
        own if own.is_alphanumeric() || own == '_' => Kind::Letters,
        _ => Kind::Signs,
    };
    let mut output = Vec::new();
    match unit {
        Unit::Character => output.extend(text.char_indices().map(|(at, _)| at)),
        Unit::Word => {
            let mut last = None;
            for (at, own) in text.char_indices() {
                let own = kind(own);
                // Пробелы принадлежат слову перед ними.
                if last.is_none() || (own != Kind::Space && last != Some(own)) {
                    output.push(at);
                }
                last = Some(own);
            }
        }
        Unit::Sentence => {
            let (mut is_closed, mut is_spaced) = (false, false);
            for (at, own) in text.char_indices() {
                if at == 0 || (is_spaced && !own.is_whitespace()) {
                    output.push(at);
                    is_closed = false;
                }
                is_spaced = is_closed && own.is_whitespace();
                is_closed = is_spaced
                    || matches!(own, '.' | '!' | '?' | '…')
                    || (is_closed && matches!(own, '"' | '»' | '”' | ')'));
            }
        }
        Unit::Paragraph => output.push(0),
    }
    output
}

/// Части одного абзаца. Конец абзаца — отдельное слово и отдельный знак, а
/// предложению принадлежит последнему.
fn parts(own: &Paragraph, unit: Unit) -> Vec<Span> {
    if unit == Unit::Paragraph {
        return vec![paragraph(own)];
    }
    let starts = starts(own.text(), unit);
    let ends = starts.iter().skip(1).copied().chain([own.len()]);
    let place = |offset| Position::new(own.id, offset);
    let mut output: Vec<Span> = starts
        .iter()
        .zip(ends)
        .map(|(from, to)| Span {
            start: place(*from),
            end: place(to),
            mark: false,
        })
        .collect();
    match output.last_mut() {
        Some(last) if unit == Unit::Sentence => last.mark = true,
        _ => output.push(Span {
            start: place(own.len()),
            end: place(own.len()),
            mark: true,
        }),
    }
    output
}

/// Части текста, которых касается отрезок.
pub(super) fn pieces(document: &Document, span: Span, unit: Unit) -> Result<Vec<Span>, Fault> {
    let range = touched(document, span);
    let (first, last) = (*range.start(), *range.end());
    let mut output = Vec::new();
    for (at, own) in document.paragraphs()[range].iter().enumerate() {
        let from = if at == 0 { span.start.offset } else { 0 };
        let is_last = first + at == last;
        let parts = parts(own, unit).into_iter();
        output.extend(parts.filter(|part| {
            let is_after = part.end.offset > from || (part.mark && part.end.offset >= from);
            let is_before = !is_last
                || span.mark
                || part.start.offset < span.end.offset
                // Курсор стоит внутри части.
                || (span.is_caret() && part.start.offset <= span.end.offset);
            is_after && is_before
        }));
        if output.len() > MAX_PIECES {
            return Err(Fault::MEMORY);
        }
    }
    // Курсор на границе принадлежит следующей части.
    if span.is_caret() && output.len() > 1 && unit != Unit::Paragraph {
        output.truncate(1);
    }
    Ok(output)
}

/// Соседняя граница частей. `None` — дальше текста нет.
pub(super) fn step(document: &Document, at: Position, unit: Unit, ahead: bool) -> Option<Position> {
    let at = document.clamp(at);
    let paragraphs = document.paragraphs();
    let own = index(document, at);
    let paragraph = &paragraphs[own];
    let marks = |paragraph: &Paragraph| {
        let mut own: Vec<usize> = parts(paragraph, unit)
            .iter()
            .map(|part| part.start.offset)
            .collect();
        own.dedup();
        own
    };
    if ahead {
        let next = marks(paragraph).into_iter().find(|own| *own > at.offset);
        return match next {
            Some(offset) => Some(Position::new(paragraph.id, offset)),
            None => Some(Position::new(paragraphs.get(own + 1)?.id, 0)),
        };
    }
    let last = |own: Vec<usize>, end: usize| own.into_iter().rfind(|own| *own < end);
    if let Some(offset) = last(marks(paragraph), at.offset) {
        return Some(Position::new(paragraph.id, offset));
    }
    let previous = &paragraphs[own.checked_sub(1)?];
    let offset = last(marks(previous), usize::MAX).unwrap_or(0);
    Some(Position::new(previous.id, offset))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shown(document: &Document, spans: Vec<Span>) -> Vec<String> {
        let text = |span: Span| {
            let own = document.paragraph(span.start.paragraph).unwrap();
            let mut text = own.text()[span.start.offset..span.end.offset].to_owned();
            if span.mark {
                text.push('¶');
            }
            text
        };
        spans.into_iter().map(text).collect()
    }

    #[test]
    fn places_are_counted_through_paragraphs() {
        let document = Document::from_lines(["Да", "ёж", ""]);
        // Д0 а1 ¶2 ё3 ж4 ¶5 ¶6
        assert_eq!(linear_end(&document, whole(&document)), 7);
        for at in 0..7 {
            assert_eq!(linear(&document, locate(&document, at)), at);
        }
        let span = between(&document, 1, 3);
        assert!(span.mark);
        assert_eq!(linear_end(&document, span), 3);
        assert_eq!(
            linear(&document, following(&document, span.end).unwrap()),
            3
        );
    }

    #[test]
    fn text_is_divided_like_in_word() {
        let document = Document::from_lines(["Да, это так. Правда? Нет"]);
        let all = whole(&document);
        let words = shown(&document, pieces(&document, all, Unit::Word).unwrap());
        assert_eq!(words[..4], ["Да", ", ", "это ", "так"]);
        assert_eq!(words.last().unwrap(), "¶");
        let sentences = shown(&document, pieces(&document, all, Unit::Sentence).unwrap());
        assert_eq!(sentences, ["Да, это так. ", "Правда? ", "Нет¶"]);
    }

    #[test]
    fn steps_cross_paragraph_ends() {
        let document = Document::from_lines(["аб", "в"]);
        let mut at = locate(&document, 0);
        let mut path = Vec::new();
        while let Some(next) = step(&document, at, Unit::Character, true) {
            path.push(linear(&document, next));
            at = next;
        }
        assert_eq!(path, [1, 2, 3, 4]);
        let back = step(&document, locate(&document, 3), Unit::Character, false);
        assert_eq!(back.map(|at| linear(&document, at)), Some(2));
    }
}
