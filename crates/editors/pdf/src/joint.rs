//! Одновременная правка: страницы переставляются, пометки узнаются по номеру.

use ro_session::{Carried, Concurrent, Lane, Order, Places, Step, merged};

use crate::{AnnotationId, Document, Operation, Selection};

type Edit = Step<Operation>;

impl Concurrent for Document {
    fn carry(&self, own: &Edit, over: &Edit, order: Order) -> Carried<Operation> {
        use Operation as O;
        let places = places(&over.forward);
        if places != Places::Same {
            return moved(own, &places, order);
        }
        let mine = page_of(&own.forward);
        let is_same_page = mine.is_some() && mine == page_of(&over.forward);
        match (&own.forward, &over.forward) {
            (O::RemovePage { at }, theirs) if page_of(theirs) == Some(*at) => {
                Carried::over(own.forward.clone())
            }
            (mine, theirs) if mine == theirs && !adds(mine) => Carried::none(),
            (O::SetBookmarks(mine), O::SetBookmarks(theirs)) => {
                let O::SetBookmarks(base) = &over.back else {
                    return Carried::Same;
                };
                let (mut all, has_clash) = merged(base, mine, theirs, |own| own.id);
                // Вложенная закладка без прежней родительской поднимается.
                let mut top = 0;
                for own in &mut all {
                    own.level = own.level.min(top);
                    top = own.level + 1;
                }
                Carried::merged(O::SetBookmarks(all.into()), has_clash)
            }
            (O::SetProperties(_), O::SetProperties(_))
            | (O::SetRedacting { .. }, O::SetRedacting { .. }) => {
                Carried::over(own.forward.clone())
            }
            (O::SetField { id: a, .. }, O::SetField { id: b, .. }) if a == b => {
                Carried::over(own.forward.clone())
            }
            _ if is_same_page => same_page(own, over),
            _ => Carried::Same,
        }
    }

    fn follow(&self, selection: &Selection, over: &Edit) -> Option<Selection> {
        let places = places(&over.forward);
        let last = self.pages.len().saturating_sub(1);
        if let Some(page) = places.item(selection.page) {
            let is_gone = match (&over.forward, selection.annotation) {
                (Operation::RemoveAnnotation { id, .. }, Some(known)) => *id == known,
                _ => false,
            };
            return (page != selection.page || is_gone).then(|| Selection {
                page: page.min(last),
                annotation: selection.annotation.filter(|_| !is_gone),
                ..*selection
            });
        }
        Some(Selection {
            page: selection.page.min(last),
            ..Selection::default()
        })
    }

    fn take_lane(&mut self, lane: Lane) {
        self.lane = lane;
    }
}

fn places(operation: &Operation) -> Places {
    match operation {
        Operation::InsertPage { at, .. } => Places::Added { at: *at, count: 1 },
        Operation::RemovePage { at } => Places::Removed { at: *at, count: 1 },
        Operation::MovePage { from, to } => Places::Moved {
            from: *from,
            to: *to,
        },
        _ => Places::Same,
    }
}

/// Операция добавляет новое: две одинаковые не сливаются в одну.
fn adds(operation: &Operation) -> bool {
    matches!(
        operation,
        Operation::AddOcr { .. } | Operation::TurnPage { .. }
    )
}

/// Страница, к которой относится операция.
macro_rules! page {
    ($operation:expr) => {
        match $operation {
            Operation::AddAnnotation { page, .. }
            | Operation::RemoveAnnotation { page, .. }
            | Operation::SetContents { page, .. }
            | Operation::SetAnnotation { page, .. }
            | Operation::AddOcr { page, .. }
            | Operation::RemoveOcr { page, .. }
            | Operation::SetOcrWord { page, .. }
            | Operation::TurnPage { page, .. }
            | Operation::SetLinks { page, .. }
            | Operation::SetLine { page, .. }
            | Operation::SetImage { page, .. } => Some(page),
            Operation::InsertPage { .. }
            | Operation::RemovePage { .. }
            | Operation::MovePage { .. }
            | Operation::SetBookmarks(_)
            | Operation::SetProperties(_)
            | Operation::SetField { .. }
            | Operation::SetRedacting { .. } => None,
        }
    };
}

fn page_of(operation: &Operation) -> Option<usize> {
    page!(operation).copied()
}

/// Правка после чужой вставки, удаления или перестановки страниц.
fn moved(own: &Edit, places: &Places, order: Order) -> Carried<Operation> {
    use Operation as O;
    let mut output = own.forward.clone();
    match &mut output {
        O::InsertPage { at, .. } => *at = places.gap(*at, order),
        O::RemovePage { at } => match places.item(*at) {
            Some(moved) => *at = moved,
            None => return Carried::none(),
        },
        O::MovePage { from, to } => match places.item(*from) {
            Some(moved) => (*from, *to) = (moved, places.item(*to).unwrap_or(moved)),
            None => return Carried::removed(),
        },
        operation => {
            let Some(page) = page!(operation) else {
                return Carried::Same;
            };
            match places.item(*page) {
                Some(moved) => *page = moved,
                None => return Carried::removed(),
            }
        }
    }
    match output == own.forward {
        true => Carried::Same,
        false => Carried::one(output),
    }
}

fn same_page(own: &Edit, over: &Edit) -> Carried<Operation> {
    use Operation as O;
    if let Some(id) = annotation_of(&own.forward)
        && annotation_of(&over.forward) == Some(id)
    {
        return match (&own.forward, &over.forward) {
            (_, O::RemoveAnnotation { .. }) => Carried::removed(),
            (O::SetAnnotation { page, annotation }, O::SetContents { contents, .. }) => {
                // Вид пометки свой, текст чужой: правили разное.
                let mut annotation = annotation.clone();
                annotation.contents.clone_from(contents);
                Carried::one(O::SetAnnotation {
                    page: *page,
                    annotation,
                })
            }
            (O::SetContents { .. }, O::SetAnnotation { annotation, .. }) => match &over.back {
                O::SetAnnotation {
                    annotation: old, ..
                } if old.contents == annotation.contents => Carried::Same,
                _ => Carried::over(own.forward.clone()),
            },
            _ => Carried::over(own.forward.clone()),
        };
    }
    match (&own.forward, &over.forward) {
        // Слои распознанного текста различаются по месту.
        (O::RemoveOcr { page, index }, O::RemoveOcr { index: gone, .. }) => match index.cmp(gone) {
            std::cmp::Ordering::Less => Carried::Same,
            std::cmp::Ordering::Equal => Carried::none(),
            std::cmp::Ordering::Greater => Carried::one(O::RemoveOcr {
                page: *page,
                index: index - 1,
            }),
        },
        (O::RemoveOcr { page, index }, O::AddOcr { index: at, .. }) if at <= index => {
            Carried::one(O::RemoveOcr {
                page: *page,
                index: index + 1,
            })
        }
        (O::SetOcrWord { layer, .. }, O::RemoveOcr { index, .. }) if index == layer => {
            Carried::removed()
        }
        (
            O::SetOcrWord {
                page,
                layer,
                word,
                text,
                corrected,
            },
            O::AddOcr { index, .. } | O::RemoveOcr { index, .. },
        ) if index <= layer => Carried::one(O::SetOcrWord {
            page: *page,
            layer: match over.forward {
                O::AddOcr { .. } => layer + 1,
                _ => layer - 1,
            },
            word: *word,
            text: text.clone(),
            corrected: *corrected,
        }),
        (
            O::SetOcrWord {
                layer: a, word: x, ..
            },
            O::SetOcrWord {
                layer: b, word: y, ..
            },
        ) if (a, x) == (b, y) => Carried::over(own.forward.clone()),
        (O::SetLine { line: a, .. }, O::SetLine { line: b, .. })
        | (O::SetImage { image: a, .. }, O::SetImage { image: b, .. })
            if a == b =>
        {
            Carried::over(own.forward.clone())
        }
        // Номера ссылок на одной странице после чужой правки могли измениться.
        (O::SetLinks { .. }, O::SetLinks { .. } | O::TurnPage { .. }) => Carried::rejected(),
        // Место новой пометки задано на странице до поворота.
        (
            O::AddAnnotation { .. } | O::SetAnnotation { .. } | O::AddOcr { .. },
            O::TurnPage { .. },
        )
        | (O::SetLine { .. } | O::SetImage { .. }, O::TurnPage { .. }) => Carried::rejected(),
        _ => Carried::Same,
    }
}

fn annotation_of(operation: &Operation) -> Option<AnnotationId> {
    match operation {
        Operation::AddAnnotation { annotation, .. } => Some(annotation.id),
        Operation::SetAnnotation { annotation, .. } => Some(annotation.id),
        Operation::RemoveAnnotation { id, .. } | Operation::SetContents { id, .. } => Some(*id),
        _ => None,
    }
}
