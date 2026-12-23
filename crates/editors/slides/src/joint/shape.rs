//! Правки фигур одного слайда.

use ro_session::{Carried, Order, Places, merged_value, splice};

use super::{Edit, Gone, shape_of, text};
use crate::{Operation, Presentation, Shape, Slide, SlideId, TextPlace};

pub(super) fn carry(
    deck: &Presentation,
    own: &Edit,
    over: &Edit,
    order: Order,
) -> Carried<Operation> {
    use Operation as O;
    let places = match &over.forward {
        O::InsertShapes { at, shapes, .. } => Places::Added {
            at: *at,
            count: shapes.len(),
        },
        O::RemoveShapes { at, count, .. } => Places::Removed {
            at: *at,
            count: *count,
        },
        O::MoveShape { from, to, .. } => Places::Moved {
            from: *from,
            to: *to,
        },
        _ => Places::Same,
    };
    let is_same_shape =
        shape_of(&own.forward).is_some() && shape_of(&own.forward) == shape_of(&over.forward);
    match (&own.forward, &over.forward, &over.back) {
        // Слайд заменили целиком: порядок фигур мог стать любым.
        (
            O::InsertShapes { .. } | O::RemoveShapes { .. } | O::MoveShape { .. },
            O::ReplaceSlide(new),
            O::ReplaceSlide(old),
        ) => {
            let ids = |own: &Slide| own.shapes.iter().map(|own| own.id).collect::<Vec<_>>();
            match ids(new) == ids(old) {
                true => Carried::Same,
                false => Carried::rejected(),
            }
        }
        (O::InsertShapes { slide, at, shapes }, ..) if places != Places::Same => {
            Carried::one(O::InsertShapes {
                slide: *slide,
                at: places.gap(*at, order),
                shapes: shapes.clone(),
            })
        }
        (O::RemoveShapes { slide, at, count }, ..) if places != Places::Same => {
            let parts = places.items(*at..at + count).into_iter();
            let parts = parts.map(|range| O::RemoveShapes {
                slide: *slide,
                at: range.start,
                count: range.len(),
            });
            Carried::Moved(parts.collect())
        }
        (O::RemoveShapes { .. }, theirs, _) => {
            let gone = Gone::of(own).shapes;
            match shape_of(theirs).is_some_and(|shape| gone.contains(&shape)) {
                true => Carried::over(own.forward.clone()),
                false => Carried::Same,
            }
        }
        (O::MoveShape { slide, from, to }, ..) if places != Places::Same => {
            match places.item(*from) {
                Some(from) => Carried::one(O::MoveShape {
                    slide: *slide,
                    from,
                    to: places.item(*to).unwrap_or(from),
                }),
                None => Carried::removed(),
            }
        }
        (O::ReplaceParagraphs { .. }, O::ReplaceParagraphs { .. }, _) if is_same_shape => {
            paragraphs(own, over, order)
        }
        (O::ReplaceShape { slide, shape }, O::ReplaceShape { shape: theirs, .. }, back)
            if is_same_shape =>
        {
            let O::ReplaceShape { shape: base, .. } = back else {
                return Carried::Same;
            };
            let (shape, has_clash) = both(base, shape, theirs);
            let shape = Box::new(shape);
            Carried::merged(
                O::ReplaceShape {
                    slide: *slide,
                    shape,
                },
                has_clash,
            )
        }
        // Фигура целиком несёт с собой прежний текст и место.
        (O::ReplaceShape { slide, shape }, theirs, _) if is_same_shape => {
            match replayed(deck, *slide, shape, theirs) {
                Some(shape) => Carried::one(O::ReplaceShape {
                    slide: *slide,
                    shape: Box::new(shape),
                }),
                None => Carried::over(own.forward.clone()),
            }
        }
        (O::ReplaceParagraphs { place, .. }, theirs, back) if is_same_shape => {
            match lines(theirs, *place) == lines(back, *place) {
                true => Carried::Same,
                false => Carried::rejected(),
            }
        }
        (O::ReplaceParagraphs { place, .. }, O::ReplaceSlide(new), O::ReplaceSlide(old)) => {
            let text = |own: &Slide| own.shape(place.shape).ok().cloned();
            match text(new).map(|own| own.text) == text(old).map(|own| own.text)
                && text(new).map(|own| own.table) == text(old).map(|own| own.table)
            {
                true => Carried::Same,
                false => Carried::rejected(),
            }
        }
        (O::SetFrame { .. }, O::SetFrame { .. }, _) if is_same_shape => {
            match own.forward == over.forward {
                true => Carried::none(),
                false => Carried::over(own.forward.clone()),
            }
        }
        (O::SetHidden { .. }, O::SetHidden { .. }, _) if own.forward == over.forward => {
            Carried::none()
        }
        _ => Carried::Same,
    }
}

/// Число абзацев на этом месте в новой фигуре.
fn lines(operation: &Operation, place: TextPlace) -> Option<Vec<crate::TextParagraph>> {
    let Operation::ReplaceShape { shape, .. } = operation else {
        return None;
    };
    match place.cell {
        Some((row, column)) => {
            let rows = &shape.table.as_ref()?.rows;
            Some(rows.get(row)?.cells.get(column)?.text.clone())
        }
        None => shape.text.clone(),
    }
}

fn replayed(
    deck: &Presentation,
    slide: SlideId,
    shape: &Shape,
    operation: &Operation,
) -> Option<Shape> {
    let scratch = Slide {
        id: slide,
        shapes: vec![shape.clone()],
        ..Slide::default()
    };
    deck.replayed(scratch, operation)?.shapes.pop()
}

/// Каждое свойство берётся у того, кто его поменял.
fn both(base: &Shape, own: &Shape, other: &Shape) -> (Shape, bool) {
    let mut has_clash = false;
    macro_rules! pick {
        ($($name:ident),*) => {
            Shape {
                id: own.id,
                $($name: {
                    let (value, clash) = merged_value(&base.$name, &own.$name, &other.$name);
                    has_clash |= clash;
                    value
                },)*
            }
        };
    }
    let shape = pick!(
        source,
        name,
        description,
        kind,
        geometry,
        holder,
        is_text_box,
        frame,
        own,
        look,
        text,
        body,
        levels,
        anchor,
        insets,
        flow,
        wraps,
        shrinks,
        shrink,
        chart,
        chart_source,
        table,
        group,
        diagram,
        preview,
        track,
        link,
        resource,
        crop,
        tone
    );
    (shape, has_clash)
}

fn paragraphs(own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
    use Operation as O;
    let (
        O::ReplaceParagraphs {
            place,
            first,
            count,
            with,
        },
        O::ReplaceParagraphs {
            place: other,
            first: their_first,
            count: their_count,
            with: theirs,
        },
    ) = (&own.forward, &over.forward)
    else {
        return Carried::Same;
    };
    if place != other {
        return Carried::Same;
    }
    let make = |first: usize, count: usize, with: Vec<crate::TextParagraph>| O::ReplaceParagraphs {
        place: *place,
        first,
        count,
        with,
    };
    let (range, their_range) = (
        *first..first + count,
        *their_first..their_first + their_count,
    );
    // Один и тот же абзац без новых строк сводится по знакам.
    let is_one = range == their_range && with.len() == *count && theirs.len() == *count;
    if is_one && let O::ReplaceParagraphs { with: base, .. } = &over.back {
        let mut has_clash = false;
        let all = base.iter().zip(with).zip(theirs);
        let all = all.map(|((base, own), other)| {
            let (paragraph, clash) = text::both(base, own, other, order);
            has_clash |= clash;
            paragraph
        });
        let all: Vec<_> = all.collect();
        return Carried::merged(make(*first, *count, all), has_clash);
    }
    let parts = splice(&range, with.len(), &their_range, theirs.len(), order);
    let is_overlap = range.start < their_range.end && their_range.start < range.end;
    let parts = parts.into_iter().map(|(range, has_text)| {
        let with = if has_text { with.clone() } else { Vec::new() };
        make(range.start, range.len(), with)
    });
    match is_overlap {
        true => Carried::Clash(ro_session::Loss::Replaced, parts.collect()),
        false => Carried::Moved(parts.collect()),
    }
}
