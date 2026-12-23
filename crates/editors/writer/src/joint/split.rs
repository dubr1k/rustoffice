//! Разделение абзаца: конец его текста переходит в новый абзац, и чужие правки
//! этого текста идут следом.

use std::ops::Range;

use super::text::{Span, is_restyle};
use super::{Carried, Edit, Loss, Order};
use crate::{Fragment, Operation, ParagraphId, Position};

/// Где абзац разделён и куда ушёл его конец.
struct Cut {
    range: Range<usize>,
    into: Position,
}

impl Cut {
    fn of(operation: &Operation) -> Option<Self> {
        match operation {
            Operation::Split { range, into, .. } => Some(Self {
                range: range.clone(),
                into: *into,
            }),
            _ => None,
        }
    }

    /// Новое место знака, который стоял после разреза.
    fn moved(&self, offset: usize) -> usize {
        offset - self.range.start + self.into.offset
    }

    /// Остаётся ли правка в прежнем абзаце. `is_first` решает судьбу текста,
    /// который вставлен точно в место разреза.
    fn keeps(&self, own: &Range<usize>, is_first: bool) -> bool {
        let start = self.range.start;
        own.end < start || own.end == start && (!own.is_empty() || is_first)
    }

    /// Часть правки, которая попала в новый абзац. Остальное стоит до разреза.
    fn beyond(&self, own: &Edit, span: &Span) -> Option<Operation> {
        let count = span.range.end - self.range.start;
        let with = match (&own.forward, is_restyle(own)) {
            (Operation::Replace { with, .. }, true) => {
                with.slice(with.len() - count..with.len()).ok()?
            }
            _ => Fragment::default(),
        };
        Some(Operation::Replace {
            paragraph: self.into.paragraph,
            range: self.into.offset..self.into.offset + count,
            with,
        })
    }
}

/// Каретка после разреза стоит у того же знака.
pub(super) fn follow(at: Position, over: &Edit) -> Option<Position> {
    let cut = Cut::of(&over.forward)?;
    let is_moved =
        super::target(&over.forward) == Some(at.paragraph) && at.offset > cut.range.start;
    is_moved.then(|| Position::new(cut.into.paragraph, cut.moved(at.offset)))
}

/// `None` — ни одна из правок абзац не разделяет.
pub(super) fn carry(
    own: &Edit,
    over: &Edit,
    mine: &Span,
    theirs: &Span,
    order: Order,
) -> Option<Carried<Operation>> {
    match (Cut::of(&own.forward), Cut::of(&over.forward)) {
        (None, None) => None,
        (None, Some(cut)) => Some(text(own, mine, &cut, order)),
        (Some(cut), None) => Some(match cut.keeps(&theirs.range, order == Order::Second) {
            true => shifted(own, mine, theirs),
            false => cut_rest(own, over, mine, theirs, &cut),
        }),
        // Абзац разделили оба: раньше стоящий разрез забирает и второй.
        (Some(cut), Some(other)) => {
            let (start, end) = (cut.range.start, other.range.start);
            let is_outer = start < end || start == end && order == Order::First;
            let carried = match is_outer {
                true => cut_rest(own, over, mine, theirs, &cut),
                false => match moved(&own.forward, other.into.paragraph, |at| other.moved(at)) {
                    Some(operation) => Carried::one(operation),
                    None => Carried::rejected(),
                },
            };
            // Новые абзацы встают по общему порядку, а не по порядку разрезов.
            let is_swapped = is_outer == (order == Order::Second);
            Some(match carried {
                Carried::Moved(all) if is_swapped => Carried::Clash(Loss::Replaced, all),
                other => other,
            })
        }
    }
}

/// Правка текста после чужого разреза.
fn text(own: &Edit, mine: &Span, cut: &Cut, order: Order) -> Carried<Operation> {
    let start = cut.range.start;
    if cut.keeps(&mine.range, order == Order::First) {
        return Carried::Same;
    }
    if mine.range.start >= start {
        return match moved(&own.forward, cut.into.paragraph, |at| cut.moved(at)) {
            Some(operation) => Carried::one(operation),
            None => Carried::rejected(),
        };
    }
    let Operation::Replace {
        paragraph, with, ..
    } = &own.forward
    else {
        return Carried::rejected();
    };
    let with = match is_restyle(own) {
        true => with.slice(0..start - mine.range.start).ok(),
        false => Some(with.clone()),
    };
    match (with, cut.beyond(own, mine)) {
        (Some(with), Some(beyond)) => Carried::Moved(vec![
            Operation::Replace {
                paragraph: *paragraph,
                range: mine.range.start..start,
                with,
            },
            beyond,
        ]),
        _ => Carried::rejected(),
    }
}

/// Разрез после чужой правки, которая целиком стоит перед ним.
fn shifted(own: &Edit, mine: &Span, theirs: &Span) -> Carried<Operation> {
    let shift = |at: usize| at - theirs.range.len() + theirs.len;
    ranged(own, shift(mine.range.start)..shift(mine.range.end))
}

/// Разрез после чужой правки перенесённого текста: она повторяется в новом
/// абзаце, куда этот текст ушёл в прежнем виде.
fn cut_rest(own: &Edit, over: &Edit, mine: &Span, theirs: &Span, cut: &Cut) -> Carried<Operation> {
    let Range { start, end } = mine.range;
    let rest = end.saturating_sub(theirs.range.end);
    let is_beyond = theirs.range.start >= start;
    let (again, start) = match is_beyond {
        true => {
            let mut again = moved(&over.forward, cut.into.paragraph, |at| cut.moved(at));
            // Запись сноски чужая правка уже добавила, не хватает только знака.
            if let Some(Operation::InsertNote(own)) = &mut again {
                own.note = None;
            }
            (again, start)
        }
        // Чужая замена началась до разреза, её новый текст остаётся там же.
        false if is_restyle(over) => (cut.beyond(over, theirs), start),
        false => (cut.beyond(over, theirs), theirs.range.start + theirs.len),
    };
    let end = match is_beyond || is_restyle(over) {
        true => theirs.range.start + theirs.len + rest,
        false => start + rest,
    };
    match (again, ranged(own, start..end)) {
        (Some(again), Carried::Moved(mut all)) => {
            all.insert(0, again);
            Carried::Moved(all)
        }
        (Some(again), _) => Carried::Moved(vec![again, own.forward.clone()]),
        (None, _) => Carried::rejected(),
    }
}

fn ranged(own: &Edit, new: Range<usize>) -> Carried<Operation> {
    let mut operation = own.forward.clone();
    if let Operation::Split { range, .. } = &mut operation {
        *range = new;
    }
    match operation == own.forward {
        true => Carried::Same,
        false => Carried::one(operation),
    }
}

/// Та же правка в другом абзаце.
fn moved(
    operation: &Operation,
    to: ParagraphId,
    shift: impl Fn(usize) -> usize,
) -> Option<Operation> {
    let mut operation = operation.clone();
    match &mut operation {
        Operation::Replace {
            paragraph, range, ..
        }
        | Operation::Split {
            paragraph, range, ..
        } => {
            *paragraph = to;
            *range = shift(range.start)..shift(range.end);
        }
        Operation::InsertNote(own) => own.at = Position::new(to, shift(own.at.offset)),
        Operation::RemoveNote(at) => *at = Position::new(to, shift(at.offset)),
        _ => return None,
    }
    Some(operation)
}
