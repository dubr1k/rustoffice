//! Группа слайдов, выбранная в сортировщике или на боковой панели. Она
//! действует только до изменения модели и только пока не выделена фигура.

use std::collections::BTreeSet;
use std::ops::Range;

use ro_i18n::Phrase;
use ro_session::Revision;
use ro_slides::{Operation, Presentation, Selection, SlideId, SlidesSession, SlidesTransaction};

use crate::sorter::Collapsed;

#[derive(Default)]
pub(crate) struct Picks {
    /// Номера действительны, пока не изменились документ и активный слайд.
    owner: Option<(Revision, SlideId)>,
    anchor: Option<usize>,
    indices: BTreeSet<usize>,
}

impl Picks {
    pub fn sync(&mut self, session: &SlidesSession) {
        if !self.is_owned(session) {
            *self = Self::default();
        }
    }

    /// Группа относится к этому активному слайду. Боковая панель называет
    /// его заранее: выбор сменится в конце кадра.
    pub fn remember(&mut self, session: &SlidesSession, slide: SlideId) {
        self.owner = Some((session.revision(), slide));
    }

    fn is_owned(&self, session: &SlidesSession) -> bool {
        let selection = session.selection();
        selection.shape.is_none() && self.owner == Some((session.revision(), selection.slide))
    }

    pub fn indices(&self, session: &SlidesSession) -> Option<&BTreeSet<usize>> {
        (self.multiple() && self.is_owned(session)).then_some(&self.indices)
    }

    pub fn contains(&self, index: usize) -> bool {
        self.indices.contains(&index)
    }

    pub fn multiple(&self) -> bool {
        self.indices.len() > 1
    }

    /// Выбирает слайды подряд. `visible` — интервалы, которые видны в списке.
    pub fn range(&mut self, visible: impl Iterator<Item = Range<usize>>, from: usize, to: usize) {
        let anchor = *self.anchor.get_or_insert(from);
        self.indices.clear();
        let start = anchor.min(to);
        let end = anchor.max(to) + 1;
        for slides in visible {
            self.indices
                .extend(slides.start.max(start)..slides.end.min(end));
        }
    }

    pub fn all(&mut self, session: &mut SlidesSession, collapsed: &Collapsed) {
        let deck = session.model();
        self.indices.clear();
        if deck.sections.is_empty() {
            self.indices.extend(0..deck.slides.len());
        }
        let mut start = 0;
        for section in deck.sections.iter() {
            if !collapsed.contains(section) {
                self.indices.extend(start..start + section.count);
            }
            start += section.count;
        }
        self.anchor = self.indices.first().copied();
        if let Some(first) = self.anchor {
            session.select(Selection::slide(deck.slides[first].id));
        }
        self.remember(session, session.selection().slide);
    }

    pub fn toggle(&mut self, from: usize, to: usize) -> usize {
        self.indices.insert(from);
        let lead = if self.indices.insert(to) || self.indices.len() == 1 {
            to
        } else {
            self.indices.remove(&to);
            if from == to {
                self.indices.last().copied().unwrap_or(from)
            } else {
                from
            }
        };
        self.anchor = Some(lead);
        lead
    }

    /// Объединяем соседей в интервалы и удаляем справа налево, чтобы
    /// номера оставшихся интервалов не сдвигались. Отмена одна на всю группу.
    pub fn remove(&self, deck: &Presentation) -> SlidesTransaction {
        let mut operations = Vec::new();
        let mut indices = self.indices.iter().rev().copied().peekable();
        let mut first = 0;
        while let Some(last) = indices.next() {
            first = last;
            while let Some(previous) = indices.next_if(|&at| at + 1 == first) {
                first = previous;
            }
            operations.push(Operation::RemoveSlides {
                at: first,
                count: last - first + 1,
                sections: None,
                shows: None,
            });
        }
        let next = (first..deck.slides.len())
            .find(|&at| !self.contains(at))
            .or_else(|| first.checked_sub(1));
        let selection = next
            .map(|at| Selection::slide(deck.slides[at].id))
            .unwrap_or_default();
        SlidesTransaction::new(Phrase::new("Удаление слайдов", "Delete slides"), operations)
            .select(selection)
    }
}
