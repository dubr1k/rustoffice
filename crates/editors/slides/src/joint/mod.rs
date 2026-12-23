//! Одновременная правка: как операция меняется, если другой участник успел
//! поправить ту же презентацию.

mod shape;
mod text;

use ro_session::{Carried, Concurrent, Lane, Order, Places, Step, merged, merged_value};

use crate::{
    Caret, LayoutId, Operation, Presentation, Selection, ShapeId, Slide, SlideId, TextPlace,
    TextSpan,
};

type Edit = Step<Operation>;

impl Concurrent for Presentation {
    fn carry(&self, own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
        use Operation as O;
        let gone = Gone::of(over);
        if slide_of(&own.forward).is_some_and(|slide| gone.slides.contains(&slide)) {
            return Carried::removed();
        }
        let is_same_slide =
            slide_of(&own.forward).is_some() && slide_of(&own.forward) == slide_of(&over.forward);
        if is_same_slide && shape_of(&own.forward).is_some_and(|own| gone.shapes.contains(&own)) {
            return Carried::removed();
        }
        if let Some(carried) = slides(own, over, order) {
            return carried;
        }
        if let Some(carried) = layouts(own, over, order) {
            return carried;
        }
        if is_same_slide {
            return self.same_slide(own, over, order);
        }
        match (&own.forward, &over.forward, &over.back) {
            (O::SetCustomShows(mine), O::SetCustomShows(theirs), O::SetCustomShows(base)) => {
                let (all, has_clash) = merged(base, mine, theirs, |own| own.id);
                Carried::merged(O::SetCustomShows(all.into()), has_clash)
            }
            (O::SetCustomShows(mine), O::RemoveSlides { .. }, _) => {
                // Удалённых слайдов в показах быть не должно.
                let mut all = mine.to_vec();
                for show in &mut all {
                    show.slides.retain(|own| !gone.slides.contains(own));
                }
                Carried::one(O::SetCustomShows(all.into()))
            }
            (O::RemoveSlides { .. }, theirs, _) => {
                let known = Gone::of(own).slides;
                match slide_of(theirs).is_some_and(|slide| known.contains(&slide)) {
                    true => Carried::over(own.forward.clone()),
                    false => Carried::Same,
                }
            }
            (O::SetTheme { master: a, .. }, O::SetTheme { master: b, .. }, _) if a != b => {
                Carried::Same
            }
            (O::AddMedia { name: a, .. }, O::AddMedia { name: b, .. }, _) if a != b => {
                Carried::Same
            }
            (O::RemoveMedia { name: a }, O::RemoveMedia { name: b }, _) if a != b => Carried::Same,
            (mine, theirs, _) if mine == theirs => Carried::none(),
            (
                O::SetProperties(_)
                | O::SetMacros(_)
                | O::SetSections(_)
                | O::SetShowOptions(_)
                | O::SetTheme { .. },
                theirs,
                _,
            ) if std::mem::discriminant(&own.forward) == std::mem::discriminant(theirs) => {
                Carried::over(own.forward.clone())
            }
            _ => Carried::Same,
        }
    }

    fn follow(&self, selection: &Selection, over: &Edit) -> Option<Selection> {
        let gone = Gone::of(over);
        if gone.slides.contains(&selection.slide) && self.index_of(selection.slide).is_err() {
            let at = match over.forward {
                Operation::RemoveSlides { at, .. } => at,
                _ => 0,
            };
            let near = self.slides.get(at.min(self.slides.len().saturating_sub(1)));
            return near.map(|slide| Selection::slide(slide.id));
        }
        if slide_of(&over.forward) != Some(selection.slide) {
            return None;
        }
        let is_lost = |shape: &ShapeId| gone.shapes.contains(shape);
        if selection.shape.as_ref().is_some_and(is_lost) || selection.others.iter().any(is_lost) {
            return Some(Selection::slide(selection.slide));
        }
        let place = TextPlace {
            slide: selection.slide,
            shape: selection.shape?,
            cell: selection.cell,
        };
        let span = selection.text?;
        let moved = TextSpan {
            anchor: self.follow_caret(place, span.anchor, over),
            head: self.follow_caret(place, span.head, over),
        };
        (moved != span).then(|| Selection {
            text: Some(moved),
            ..selection.clone()
        })
    }

    fn take_lane(&mut self, lane: Lane) {
        self.lane = lane;
    }
}

impl Presentation {
    fn same_slide(&self, own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
        use Operation as O;
        match (&own.forward, &over.forward, &over.back) {
            (
                O::SetComments { slide, comments },
                O::SetComments {
                    comments: theirs, ..
                },
                back,
            ) => {
                let O::SetComments { comments: base, .. } = back else {
                    return Carried::Same;
                };
                let (comments, has_clash) = merged(base, comments, theirs, |own| own.thread.id());
                Carried::merged(
                    O::SetComments {
                        slide: *slide,
                        comments,
                    },
                    has_clash,
                )
            }
            (
                O::SetEffects { slide, effects },
                O::SetEffects {
                    effects: theirs, ..
                },
                back,
            ) => {
                let O::SetEffects { effects: base, .. } = back else {
                    return Carried::Same;
                };
                let (effects, has_clash) = merged_value(base, effects, theirs);
                Carried::merged(
                    O::SetEffects {
                        slide: *slide,
                        effects,
                    },
                    has_clash,
                )
            }
            (O::ReplaceSlide(_), O::ReplaceSlide(_), _) => Carried::over(own.forward.clone()),
            // Слайд целиком несёт с собой прежнее содержимое: чужая правка
            // повторяется на нём.
            (O::ReplaceSlide(slide), theirs, _) => match self.replayed((**slide).clone(), theirs) {
                Some(slide) => Carried::one(O::ReplaceSlide(Box::new(slide))),
                None => Carried::over(own.forward.clone()),
            },
            _ => shape::carry(self, own, over, order),
        }
    }

    /// Повторяет операцию на отдельном слайде с макетами этой презентации.
    fn replayed(&self, slide: Slide, operation: &Operation) -> Option<Slide> {
        let id = slide.id;
        if id.is_page() {
            return None;
        }
        let mut scratch = Self {
            slides: vec![slide],
            sections: Default::default(),
            custom_shows: Default::default(),
            masters: self.masters.clone(),
            layouts: self.layouts.clone(),
            ..Self::default()
        };
        ro_session::Model::apply(&mut scratch, operation).ok()?;
        scratch.slides.pop().filter(|own| own.id == id)
    }

    fn follow_caret(&self, place: TextPlace, at: Caret, over: &Edit) -> Caret {
        let (
            Operation::ReplaceParagraphs {
                place: other,
                first,
                count,
                with,
            },
            Operation::ReplaceParagraphs { with: old, .. },
        ) = (&over.forward, &over.back)
        else {
            return at;
        };
        if *other != place || at.paragraph < *first {
            return at;
        }
        if at.paragraph >= first + count {
            return Caret::new(at.paragraph - count + with.len(), at.offset);
        }
        let line = at.paragraph - first;
        let line = line.min(with.len().saturating_sub(1));
        match (old.get(line), with.get(line)) {
            (Some(old), Some(new)) => Caret::new(
                first + line,
                text::follow(&old.text(), &new.text(), at.offset),
            ),
            _ => Caret::new(first + line, 0),
        }
    }
}

/// Что пропало после операции.
#[derive(Default)]
struct Gone {
    slides: Vec<SlideId>,
    shapes: Vec<ShapeId>,
}

impl Gone {
    fn of(step: &Edit) -> Self {
        match (&step.forward, &step.back) {
            (Operation::RemoveSlides { .. }, Operation::InsertSlides { slides, .. }) => Self {
                slides: slides.iter().map(|own| own.id).collect(),
                ..Self::default()
            },
            (Operation::RemoveShapes { .. }, Operation::InsertShapes { shapes, .. }) => Self {
                shapes: shapes.iter().map(|own| own.id).collect(),
                ..Self::default()
            },
            (Operation::ReplaceSlide(new), Operation::ReplaceSlide(old)) => {
                let old = old.shapes.iter().map(|own| own.id);
                Self {
                    shapes: old.filter(|id| new.shape(*id).is_err()).collect(),
                    ..Self::default()
                }
            }
            _ => Self::default(),
        }
    }
}

/// Слайд, к которому относится операция.
fn slide_of(operation: &Operation) -> Option<SlideId> {
    use Operation as O;
    match operation {
        O::SetFrame { slide, .. }
        | O::SetHidden { slide, .. }
        | O::SetEffects { slide, .. }
        | O::SetComments { slide, .. }
        | O::InsertShapes { slide, .. }
        | O::RemoveShapes { slide, .. }
        | O::MoveShape { slide, .. }
        | O::ReplaceShape { slide, .. } => Some(*slide),
        O::ReplaceParagraphs { place, .. } => Some(place.slide),
        O::ReplaceSlide(slide) => Some(slide.id),
        _ => None,
    }
}

fn shape_of(operation: &Operation) -> Option<ShapeId> {
    match operation {
        Operation::SetFrame { shape, .. } => Some(*shape),
        Operation::ReplaceShape { shape, .. } => Some(shape.id),
        Operation::ReplaceParagraphs { place, .. } => Some(place.shape),
        _ => None,
    }
}

/// Правки порядка и состава слайдов.
fn slides(own: &Edit, over: &Edit, order: Order) -> Option<Carried<Operation>> {
    use Operation as O;
    let (places, has_sections) = match &over.forward {
        O::InsertSlides { at, slides, .. } => {
            let count = slides.len();
            (Places::Added { at: *at, count }, true)
        }
        O::RemoveSlides { at, count, .. } => {
            let (at, count) = (*at, *count);
            (Places::Removed { at, count }, true)
        }
        O::MoveSlide { from, to, .. } => {
            let (from, to) = (*from, *to);
            (Places::Moved { from, to }, true)
        }
        O::ReorderSlides { order, .. } => (Places::Ordered(order.clone()), true),
        O::SetSections(_) => (Places::Same, true),
        // Сколько слайдов было в секции, из операции не узнать.
        O::MoveSection { .. } => {
            let is_ordered = matches!(
                own.forward,
                O::InsertSlides { .. }
                    | O::RemoveSlides { .. }
                    | O::MoveSlide { .. }
                    | O::ReorderSlides { .. }
                    | O::SetSections(_)
                    | O::MoveSection { .. }
            );
            return is_ordered.then(Carried::rejected);
        }
        _ => return None,
    };
    // Состав секций и показов посчитан до чужой правки, его выведет модель.
    Some(match &own.forward {
        O::InsertSlides { at, slides, .. } => Carried::one(O::InsertSlides {
            at: places.gap(*at, order),
            slides: slides.clone(),
            sections: None,
            shows: None,
        }),
        O::RemoveSlides { at, count, .. } => {
            let parts = places.items(*at..at + count).into_iter();
            let parts = parts.map(|range| O::RemoveSlides {
                at: range.start,
                count: range.len(),
                sections: None,
                shows: None,
            });
            Carried::Moved(parts.collect())
        }
        O::MoveSlide { from, to, .. } => match places.item(*from) {
            Some(from) => Carried::one(O::MoveSlide {
                from,
                to: places.item(*to).unwrap_or(from),
                sections: None,
            }),
            None => Carried::removed(),
        },
        O::ReorderSlides { .. } | O::SetSections(_) | O::MoveSection { .. } if has_sections => {
            match own.forward == over.forward {
                true => Carried::none(),
                false => Carried::rejected(),
            }
        }
        _ => return None,
    })
}

/// Макеты различаются по месту в списке, поэтому вставка сдвигает их номера.
fn layouts(own: &Edit, over: &Edit, order: Order) -> Option<Carried<Operation>> {
    use Operation as O;
    let places = match &over.forward {
        O::InsertLayout { at, .. } => Places::Added { at: *at, count: 1 },
        O::RemoveLayout { at } => Places::Removed { at: *at, count: 1 },
        _ => return None,
    };
    if slide_of(&own.forward).is_some_and(SlideId::is_page) {
        return Some(Carried::rejected());
    }
    let moved = |layout: LayoutId| {
        let index = places.item(layout.0 as usize)?;
        u32::try_from(index).ok().map(LayoutId)
    };
    let slide = |own: &Slide| {
        let mut own = own.clone();
        own.layout = moved(own.layout)?;
        Some(own)
    };
    Some(match &own.forward {
        O::InsertLayout { at, layout } => Carried::one(O::InsertLayout {
            at: places.gap(*at, order),
            layout: layout.clone(),
        }),
        O::RemoveLayout { at } => match places.item(*at) {
            Some(at) => Carried::one(O::RemoveLayout { at }),
            None => Carried::none(),
        },
        O::RenameLayout { layout, name } => match moved(*layout) {
            Some(layout) => Carried::one(O::RenameLayout {
                layout,
                name: name.clone(),
            }),
            None => Carried::removed(),
        },
        O::ReplaceSlide(own) => match slide(own) {
            Some(own) => Carried::one(O::ReplaceSlide(Box::new(own))),
            None => Carried::removed(),
        },
        O::InsertSlides {
            at,
            slides,
            sections,
            shows,
        } => match slides.iter().map(slide).collect() {
            Some(slides) => Carried::one(O::InsertSlides {
                at: *at,
                slides,
                sections: sections.clone(),
                shows: shows.clone(),
            }),
            None => Carried::removed(),
        },
        _ => return None,
    })
}
