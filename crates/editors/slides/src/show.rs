use std::sync::Arc;

use crate::{Presentation, Slide, SlideId};

/// Показ презентации. Держит только место в ней и читает актуальную модель.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Show {
    /// Номер показанного слайда в презентации.
    index: usize,
    /// Порядок произвольного показа. `None` — вся презентация подряд.
    order: Option<Order>,
    /// После последнего слайда показ начинается заново.
    pub loops: bool,
    /// Куда вернуться, когда закончится показ, открытый по ссылке.
    back_to: Option<Box<Show>>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Order {
    slides: Arc<[SlideId]>,
    /// Место в списке: слайд может стоять в нём дважды.
    at: usize,
}

impl Show {
    /// Начинает с указанного слайда. Явно выбранный скрытый слайд
    /// показывается.
    pub fn start(presentation: &Presentation, index: usize) -> Option<Self> {
        presentation.slides.get(index).map(|_| Self {
            index,
            order: None,
            loops: false,
            back_to: None,
        })
    }

    pub fn from_beginning(presentation: &Presentation) -> Option<Self> {
        let index = presentation.slides.iter().position(|slide| !slide.hidden)?;
        Self::start(presentation, index)
    }

    /// Начинает произвольный показ с первого нескрытого слайда.
    pub fn custom(presentation: &Presentation, id: u32) -> Option<Self> {
        let slides: Arc<[SlideId]> = presentation.custom_show(id)?.slides.as_slice().into();
        let mut show = Self::start(presentation, 0)?;
        show.order = Some(Order { slides, at: 0 });
        show.to_first(presentation).then_some(show)
    }

    /// Произвольный показ, после которого продолжится этот.
    pub fn nested(&self, presentation: &Presentation, id: u32, returns: bool) -> Option<Self> {
        let mut show = Self::custom(presentation, id)?;
        show.back_to = returns.then(|| Box::new(self.clone()));
        Some(show)
    }

    /// Номер слайда в презентации.
    pub fn index(&self) -> usize {
        self.index
    }

    /// Место в показе, начиная с нуля.
    pub fn place(&self) -> usize {
        self.order.as_ref().map_or(self.index, |order| order.at)
    }

    /// Номера слайдов показа по порядку. Удалённые во время показа не входят.
    pub fn stops(&self, presentation: &Presentation) -> Vec<usize> {
        match &self.order {
            None => (0..presentation.slides.len()).collect(),
            Some(order) => {
                let known = order.slides.iter();
                known
                    .filter_map(|id| presentation.index_of(*id).ok())
                    .collect()
            }
        }
    }

    pub fn slide<'a>(&self, presentation: &'a Presentation) -> Option<&'a Slide> {
        presentation.slides.get(self.index)
    }

    /// Переходит на место в показе. Скрытый слайд, выбранный явно,
    /// показывается.
    pub fn to_place(&mut self, presentation: &Presentation, place: usize) -> bool {
        let Some(index) = self.stops(presentation).get(place).copied() else {
            return false;
        };
        self.index = index;
        if let Some(order) = &mut self.order {
            order.at = place;
        }
        true
    }

    /// Переходит к слайду презентации. Если его нет в произвольном показе, он
    /// появляется вне очереди.
    pub fn to_slide(&mut self, presentation: &Presentation, index: usize) -> bool {
        if index >= presentation.slides.len() {
            return false;
        }
        let stops = self.stops(presentation);
        let here = self.place();
        let ahead = (here..stops.len()).find(|place| stops[*place] == index);
        let place = ahead.or_else(|| stops.iter().position(|stop| *stop == index));
        match place {
            Some(place) => self.to_place(presentation, place),
            None => {
                self.index = index;
                true
            }
        }
    }

    pub fn to_first(&mut self, presentation: &Presentation) -> bool {
        let stops = self.stops(presentation);
        let first = stops.iter().position(|at| !presentation.slides[*at].hidden);
        first.is_some_and(|place| self.to_place(presentation, place))
    }

    pub fn to_last(&mut self, presentation: &Presentation) -> bool {
        let stops = self.stops(presentation);
        let last = stops
            .iter()
            .rposition(|at| !presentation.slides[*at].hidden);
        last.is_some_and(|place| self.to_place(presentation, place))
    }

    /// Переходит вперёд, пропуская скрытые слайды. `false` означает конец показа.
    pub fn advance(&mut self, presentation: &Presentation) -> bool {
        let stops = self.stops(presentation);
        let next = (self.place() + 1..stops.len())
            .find(|place| !presentation.slides[stops[*place]].hidden);
        if let Some(place) = next {
            return self.to_place(presentation, place);
        }
        if let Some(back) = self.back_to.take() {
            *self = *back;
            return true;
        }
        self.loops && self.to_first(presentation)
    }

    pub fn back(&mut self, presentation: &Presentation) -> bool {
        let stops = self.stops(presentation);
        let previous = (0..self.place().min(stops.len()))
            .rev()
            .find(|place| !presentation.slides[stops[*place]].hidden);
        previous.is_some_and(|place| self.to_place(presentation, place))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::CustomShow;

    fn deck() -> Presentation {
        let slides = (0..4).map(|index| Slide {
            id: SlideId(256 + index),
            hidden: index == 1,
            ..Slide::default()
        });
        let own = |id, slides: &[u32]| CustomShow {
            id,
            name: format!("Показ {id}"),
            slides: slides.iter().map(|id| SlideId(*id)).collect(),
        };
        Presentation {
            slides: slides.collect(),
            custom_shows: [own(0, &[259, 257, 256, 259]), own(1, &[258])].into(),
            ..Presentation::default()
        }
    }

    #[test]
    fn custom_show_keeps_its_own_order() {
        let deck = deck();
        let mut show = Show::custom(&deck, 0).unwrap();
        assert_eq!((show.index(), show.place()), (3, 0));
        assert!(show.advance(&deck));
        assert_eq!((show.index(), show.place()), (0, 2));
        assert!(show.advance(&deck));
        assert_eq!((show.index(), show.place()), (3, 3));
        assert!(!show.advance(&deck));
        show.loops = true;
        assert!(show.advance(&deck));
        assert_eq!(show.place(), 0);
        assert!(!show.back(&deck));
    }

    #[test]
    fn nested_show_returns_to_the_slide_with_the_link() {
        let deck = deck();
        let mut show = Show::custom(&deck, 0).unwrap();
        show.to_place(&deck, 2);
        let mut nested = show.nested(&deck, 1, true).unwrap();
        assert_eq!(nested.index(), 2);
        assert!(nested.advance(&deck));
        assert_eq!(nested, show);
        assert!(!show.nested(&deck, 1, false).unwrap().advance(&deck));
        assert!(show.nested(&deck, 7, true).is_none());
    }
}
