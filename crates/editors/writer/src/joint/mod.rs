//! Одновременная правка: как операция меняется, если другой участник успел
//! поправить тот же документ.

mod shape;
mod split;
mod text;

use ro_session::{Carried, Concurrent, Lane, Loss, Order, Step, merged, merged_value, splice};

use crate::{Document, Operation, ParagraphId, Position, Selection, Sources};
use shape::Shape;

type Edit = Step<Operation>;

impl Concurrent for Document {
    fn carry(&self, own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
        carry(own, over, order)
    }

    fn follow(&self, selection: &Selection, over: &Edit) -> Option<Selection> {
        let moved = Selection {
            anchor: self.follow_position(selection.anchor, over),
            head: self.follow_position(selection.head, over),
        };
        (moved != *selection).then_some(moved)
    }

    fn take_lane(&mut self, lane: Lane) {
        self.lane = lane;
        self.recount();
    }

    /// Чужая правка закрыла бы колонтитул, в котором человек пишет.
    fn aside<T>(&mut self, work: impl FnOnce(&mut Self) -> T) -> T {
        let open = self.aside.as_ref().map(|own| (own.place, own.selection));
        let output = work(self);
        match open {
            Some((place, selection)) if self.open_band() != Some(place) => {
                self.leave_band();
                if self.enter_band(place).is_ok()
                    && let Some(aside) = &mut self.aside
                {
                    aside.selection = selection;
                }
            }
            Some(_) => {}
            None => drop(self.leave_band()),
        }
        output
    }
}

impl Document {
    fn follow_position(&self, at: Position, over: &Edit) -> Position {
        let shape = Shape::of(over);
        if shape.gone.contains(&at.paragraph) && self.index_of(at.paragraph).is_err() {
            // Абзац удалили: курсор встаёт на то же место документа.
            let index = shape.removed.first().copied().unwrap_or(0);
            let last = self.paragraphs().len().saturating_sub(1);
            let near = self.paragraphs().get(index.min(last));
            return near.map_or(at, |own| Position::new(own.id, 0));
        }
        if let Some(moved) = split::follow(at, over) {
            return moved;
        }
        match text::Span::of(&over.forward) {
            Some(span) if span.paragraph == at.paragraph && !text::is_restyle(over) => {
                Position::new(at.paragraph, span.follow(at.offset))
            }
            _ => at,
        }
    }
}

fn carry(own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
    use Operation as O;
    match (&own.forward, &over.forward) {
        // Колонтитулы — отдельные тексты со своими номерами абзацев.
        (O::Within(place, inner), O::Within(other, theirs)) if place == other => {
            let (O::Within(_, back), O::Within(_, their_back)) = (&own.back, &over.back) else {
                return Carried::Same;
            };
            let own = Step {
                forward: (**inner).clone(),
                back: (**back).clone(),
            };
            let over = Step {
                forward: (**theirs).clone(),
                back: (**their_back).clone(),
            };
            let wrap = |all: Vec<O>| -> Vec<O> {
                let all = all.into_iter();
                all.map(|own| O::Within(*place, Box::new(own))).collect()
            };
            return match carry(&own, &over, order) {
                Carried::Same => Carried::Same,
                Carried::Moved(all) => Carried::Moved(wrap(all)),
                Carried::Clash(loss, all) => Carried::Clash(loss, wrap(all)),
            };
        }
        (O::Within(place, _), _) => {
            let gone = Shape::of(over).gone;
            return match place.end.is_some_and(|end| gone.contains(&end)) {
                true => Carried::removed(),
                false => Carried::Same,
            };
        }
        (_, O::Within(..) | O::Open(_)) | (O::Open(_), _) => return Carried::Same,
        (O::SetComments(mine), O::SetComments(theirs)) => {
            if let O::SetComments(base) = &over.back {
                let (all, has_clash) = merged(base, mine, theirs, |own| own.thread.id());
                return Carried::merged(O::SetComments(all), has_clash);
            }
        }
        (O::SetSources(mine), O::SetSources(theirs)) => {
            if let O::SetSources(base) = &over.back {
                let (items, has_clash) = merged(&base.items, &mine.items, &theirs.items, |own| {
                    own.tag.clone()
                });
                let (style, _) = merged_value(&base.style, &mine.style, &theirs.style);
                let (cited_only, _) =
                    merged_value(&base.cited_only, &mine.cited_only, &theirs.cited_only);
                let sources = Sources {
                    style,
                    items,
                    cited_only,
                };
                return Carried::merged(O::SetSources(Box::new(sources)), has_clash);
            }
        }
        _ => {}
    }
    let shape = Shape::of(over);
    let is_gone = target(&own.forward).is_some_and(|own| shape.gone.contains(&own));
    if is_gone {
        // Удалить удалённое — не спор.
        return match own.forward {
            O::Remove { .. } | O::RemoveNote(_) => Carried::none(),
            _ => Carried::removed(),
        };
    }
    if let Some(carried) = text::carry(own, over, order) {
        return carried;
    }
    if let Some(carried) = shape::carry(own, over, &shape, order) {
        return carried;
    }
    if own.forward == over.forward {
        return Carried::none();
    }
    match is_same_slot(&own.forward, &over.forward) {
        true => Carried::over(own.forward.clone()),
        false => Carried::Same,
    }
}

/// Абзац, без которого операция теряет смысл.
fn target(operation: &Operation) -> Option<ParagraphId> {
    use Operation as O;
    match operation {
        O::ImageWrap(id, ..)
        | O::ImageSize(id, ..)
        | O::PictureData(id, ..)
        | O::PictureLook(id, ..)
        | O::Chart(id, ..)
        | O::Shape(id, ..)
        | O::ParagraphLayout(id, _)
        | O::Mark(id, _)
        | O::Replace { paragraph: id, .. }
        | O::Split { paragraph: id, .. }
        | O::SetStyle { paragraph: id, .. }
        | O::SetPageRule { paragraph: id, .. }
        | O::SetAlignment { paragraph: id, .. }
        | O::SetList { paragraph: id, .. }
        | O::Remove { paragraph: id } => Some(*id),
        O::Section(id, _) => *id,
        O::InsertNote(content) => Some(content.at.paragraph),
        O::RemoveNote(at) => Some(at.paragraph),
        O::SetEquation { place, .. } => Some(place.paragraph),
        _ => None,
    }
}

/// Номер объекта в абзаце, к которому относится операция.
fn object(operation: &Operation) -> Option<usize> {
    use Operation as O;
    match operation {
        O::ImageWrap(_, index, _)
        | O::ImageSize(_, index, _)
        | O::PictureData(_, index, ..)
        | O::PictureLook(_, index, _)
        | O::Chart(_, index, _)
        | O::Shape(_, index, _) => Some(*index),
        O::SetEquation { place, .. } => Some(place.object),
        _ => None,
    }
}

/// Задают ли операции одно и то же свойство.
fn is_same_slot(own: &Operation, over: &Operation) -> bool {
    use Operation as O;
    if std::mem::discriminant(own) != std::mem::discriminant(over) {
        // Формат абзаца целиком и одно его свойство.
        let is_part = |own: &O| matches!(own, O::SetPageRule { .. } | O::SetAlignment { .. });
        let is_whole = |own: &O| matches!(own, O::ParagraphLayout(..));
        return target(own) == target(over)
            && (is_part(own) && is_whole(over) || is_whole(own) && is_part(over));
    }
    if target(own) != target(over) || object(own) != object(over) {
        return false;
    }
    match (own, over) {
        (O::SetPageRule { rule: a, .. }, O::SetPageRule { rule: b, .. }) => a == b,
        (O::PutStyle { id: a, .. }, O::PutStyle { id: b, .. }) => a == b,
        (O::PutList(a, _), O::PutList(b, _)) => a == b,
        (O::NoteText(a, id, _), O::NoteText(b, other, _)) => (a, id) == (b, other),
        (O::BorderStyle(a, side, _), O::BorderStyle(b, other, _)) => (a, side) == (b, other),
        (O::TableBorders(a, _), O::TableBorders(b, _)) => a == b,
        (O::HeadingRows(a, _), O::HeadingRows(b, _)) => a == b,
        (O::ColumnPair(a, first, _), O::ColumnPair(b, other, _)) => {
            a == b && first.abs_diff(*other) < 2
        }
        (O::Insert { .. } | O::InsertTable(_) | O::RemoveTable(_), _) => false,
        _ => true,
    }
}

/// Удаление абзаца, в котором другой что-то написал.
fn overrides(own: &Operation, over: &Operation) -> bool {
    matches!(own, Operation::Remove { .. }) && target(own) == target(over)
}
