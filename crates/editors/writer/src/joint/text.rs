//! Правки текста абзаца. Оформление тоже меняется заменой текста на тот же
//! самый, поэтому его приходится узнавать.

use std::ops::Range;

use super::{
    Carried, Edit, Loss, Order, merged, merged_value, object, overrides, splice, split, target,
};
use crate::{Fragment, NoteContent, OBJECT, Operation, ParagraphId, Position, TextFormat};

/// Замена участка текста.
pub(super) struct Span {
    pub paragraph: ParagraphId,
    pub range: Range<usize>,
    /// Длина нового текста.
    pub len: usize,
}

impl Span {
    pub fn of(operation: &Operation) -> Option<Self> {
        let mark = OBJECT.len_utf8();
        let (paragraph, range, len) = match operation {
            Operation::Replace {
                paragraph,
                range,
                with,
            }
            | Operation::Split {
                paragraph,
                range,
                with,
                ..
            } => (*paragraph, range.clone(), with.len()),
            Operation::InsertNote(own) => (own.at.paragraph, own.at.offset..own.at.offset, mark),
            Operation::RemoveNote(at) => (at.paragraph, at.offset..at.offset + mark, 0),
            _ => return None,
        };
        Some(Self {
            paragraph,
            range,
            len,
        })
    }

    /// Место курсора после замены. Вставка у самого курсора его не толкает.
    pub fn follow(&self, offset: usize) -> usize {
        let Range { start, end } = self.range;
        if offset <= start {
            offset
        } else if offset >= end {
            offset - end + start + self.len
        } else {
            start + self.len
        }
    }
}

fn content(operation: &Operation) -> Option<&Fragment> {
    match operation {
        Operation::Replace { with, .. } => Some(with),
        _ => None,
    }
}

/// Текст остался прежним, изменилось оформление.
pub(super) fn is_restyle(step: &Edit) -> bool {
    match (content(&step.forward), content(&step.back)) {
        (Some(new), Some(old)) => {
            !new.is_empty()
                && new.text() == old.text()
                && new.objects().len() == old.objects().len()
        }
        _ => false,
    }
}

/// `None` — операции не про текст одного абзаца.
pub(super) fn carry(own: &Edit, over: &Edit, order: Order) -> Option<Carried<Operation>> {
    let theirs = Span::of(&over.forward)?;
    if target(&own.forward) != Some(theirs.paragraph) {
        return None;
    }
    if overrides(&own.forward, &over.forward) {
        // Оформление удалённого текста никто не хватится.
        return Some(match is_restyle(over) || theirs.len == 0 {
            true => Carried::Same,
            false => Carried::over(own.forward.clone()),
        });
    }
    let Some(mine) = Span::of(&own.forward) else {
        // Объекты абзаца считаются по порядку, замена могла его сбить.
        let count = |step: &Operation| match step {
            Operation::Replace { with, .. } | Operation::Split { with, .. } => with.objects().len(),
            Operation::InsertNote(_) => 1,
            _ => 0,
        };
        let is_shifted = count(&over.forward) != count(&over.back);
        return (object(&own.forward).is_some() && is_shifted).then(Carried::rejected);
    };
    if let Some(carried) = split::carry(own, over, &mine, &theirs, order) {
        return Some(carried);
    }
    if is_restyle(over) {
        return Some(match is_restyle(own) {
            true => restyle_both(own, over, &mine, &theirs),
            false => Carried::Same,
        });
    }
    if is_restyle(own) {
        return Some(restyle_rest(own, &mine, &theirs));
    }
    Some(replace(own, over, &mine, &theirs, order))
}

fn replace(
    own: &Edit,
    over: &Edit,
    mine: &Span,
    theirs: &Span,
    order: Order,
) -> Carried<Operation> {
    let parts = splice(&mine.range, mine.len, &theirs.range, theirs.len, order);
    let note = |index: usize| match (&over.forward, &over.back) {
        (Operation::InsertNote(theirs), _) => match &theirs.note {
            Some((at, _)) if *at <= index => index + 1,
            _ => index,
        },
        (_, Operation::InsertNote(theirs)) => match &theirs.note {
            Some((at, _)) if *at < index => index - 1,
            _ => index,
        },
        _ => index,
    };
    let output: Vec<Operation> = match &own.forward {
        Operation::Replace {
            paragraph, with, ..
        } => {
            let parts = parts.into_iter();
            let parts = parts.map(|(range, has_text)| Operation::Replace {
                paragraph: *paragraph,
                range,
                with: match has_text {
                    true => with.clone(),
                    false => Fragment::default(),
                },
            });
            parts.collect()
        }
        Operation::InsertNote(own) => {
            let start = parts
                .first()
                .map_or(own.at.offset, |(range, _)| range.start);
            vec![Operation::InsertNote(Box::new(NoteContent {
                at: Position::new(own.at.paragraph, start),
                mark: own.mark.clone(),
                note: own.note.clone().map(|(index, own)| (note(index), own)),
            }))]
        }
        // Знак сноски уже удалён вместе с текстом вокруг.
        _ => parts
            .into_iter()
            .filter(|(range, _)| !range.is_empty())
            .map(|(range, _)| Operation::RemoveNote(Position::new(mine.paragraph, range.start)))
            .collect(),
    };
    let is_overlap = mine.range.start < theirs.range.end && theirs.range.start < mine.range.end;
    match is_overlap && mine.len > 0 && theirs.len > 0 {
        // Оба написали своё вместо одного текста: остаются оба варианта.
        true => Carried::Clash(Loss::Replaced, output),
        false if matches!(&*output, [only] if *only == own.forward) => Carried::Same,
        false => Carried::Moved(output),
    }
}

/// Оформление ложится на то, что от текста осталось.
fn restyle_rest(own: &Edit, mine: &Span, theirs: &Span) -> Carried<Operation> {
    let Some(with) = content(&own.forward) else {
        return Carried::Same;
    };
    let Range { start, end } = mine.range;
    let (from, to) = (theirs.range.start, theirs.range.end);
    if end <= from {
        return Carried::Same;
    }
    let shift = |at: usize| at - to + from + theirs.len;
    let mut output = Vec::new();
    let mut add = |piece: Range<usize>, at: usize| {
        if piece.is_empty() {
            return true;
        }
        let Ok(with) = with.slice(piece.start - start..piece.end - start) else {
            return false;
        };
        output.push(Operation::Replace {
            paragraph: mine.paragraph,
            range: at..at + piece.len(),
            with,
        });
        true
    };
    let left = start..from.clamp(start, end);
    let right = to.clamp(start, end)..end;
    let is_whole = add(left.clone(), left.start)
        && (right.is_empty() || add(right.clone(), shift(right.start)));
    match is_whole {
        true => Carried::Moved(output),
        false => Carried::rejected(),
    }
}

/// Оба меняли оформление: каждое свойство берётся у того, кто его задал.
fn restyle_both(own: &Edit, over: &Edit, mine: &Span, theirs: &Span) -> Carried<Operation> {
    let start = mine.range.start.max(theirs.range.start);
    let end = mine.range.end.min(theirs.range.end);
    if start >= end {
        return Carried::Same;
    }
    let all = (
        content(&own.forward),
        content(&own.back),
        content(&over.forward),
    );
    let (Some(new), Some(old), Some(other)) = all else {
        return Carried::Same;
    };
    let mut has_clash = false;
    let mut output = Fragment::default();
    let mut at = mine.range.start;
    while at < mine.range.end {
        let own_at = at - mine.range.start;
        let (format, own_end) = run(new, own_at);
        let (base, base_end) = run(old, own_at);
        let mut format = format.clone();
        // До какого места оформление у всех сторон постоянно.
        let mut next = mine.range.start + own_end.min(base_end);
        if (start..end).contains(&at) {
            let (theirs_format, their_end) = run(other, at - theirs.range.start);
            next = next.min(theirs.range.start + their_end).min(end);
            let (both, clashes) = both_formats(base, &format, theirs_format);
            format = both;
            has_clash |= clashes;
        } else if at < start {
            next = next.min(start);
        }
        // Пустой кусок остановил бы проход на месте.
        let piece = own_at..next.max(at) - mine.range.start;
        let Some(piece) = new.slice(piece).ok().filter(|own| !own.is_empty()) else {
            return Carried::over(own.forward.clone());
        };
        output.extend(piece.restyle(|own| own.clone_from(&format)));
        at = next;
    }
    let operation = Operation::Replace {
        paragraph: mine.paragraph,
        range: mine.range.clone(),
        with: output,
    };
    Carried::merged(operation, has_clash)
}

/// Оформление в этом месте и конец куска с ним.
fn run(content: &Fragment, offset: usize) -> (&TextFormat, usize) {
    static PLAIN: std::sync::LazyLock<TextFormat> = std::sync::LazyLock::new(TextFormat::default);
    let mut end = 0;
    for run in content.runs() {
        end += run.len;
        if offset < end {
            return (&run.format, end);
        }
    }
    (&PLAIN, content.len())
}

fn both_formats(base: &TextFormat, own: &TextFormat, other: &TextFormat) -> (TextFormat, bool) {
    let mut has_clash = false;
    macro_rules! pick {
        ($($name:ident),*) => {
            TextFormat {
                $($name: {
                    let (value, clash) = merged_value(&base.$name, &own.$name, &other.$name);
                    has_clash |= clash;
                    value
                },)*
                comments: {
                    let mut all =
                        merged(&base.comments, &own.comments, &other.comments, |id| *id).0;
                    all.sort_unstable();
                    all
                },
                bookmarks: {
                    let key = |name: &std::sync::Arc<str>| name.clone();
                    let mut all = merged(&base.bookmarks, &own.bookmarks, &other.bookmarks, key).0;
                    all.sort_unstable();
                    all
                },
            }
        };
    }
    let format = pick!(
        bold,
        italic,
        underline,
        strike,
        half_points,
        color,
        fill,
        font,
        style,
        revision,
        link,
        control
    );
    (format, has_clash)
}
