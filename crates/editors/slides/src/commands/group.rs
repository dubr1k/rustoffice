//! Перенос группы без клонирования содержимого слайдов и копирование
//! с новыми номерами. Промежуток задаётся до извлечения группы.

use std::collections::BTreeSet;

use ro_i18n::Phrase;

use crate::{EditError, Operation, Presentation, Sections, Selection, SlideId, SlidesTransaction};

/// Идентификаторы слайдов PPTX занимают нижнюю половину диапазона u32.
pub(super) fn copy_id(base: u32, offset: usize) -> Result<SlideId, EditError> {
    let offset = u32::try_from(offset).map_err(|_| EditError::SameNumber)?;
    base.checked_add(offset)
        .filter(|id| *id <= i32::MAX as u32)
        .map(SlideId)
        .ok_or(EditError::SameNumber)
}

impl Presentation {
    /// Номера исходных слайдов и промежуток перед слайдом с номером `slot`
    /// считаются с нуля. Пустая секция тоже может принять группу.
    pub fn transfer_slides(
        &self,
        indices: &BTreeSet<usize>,
        slot: usize,
        section: Option<usize>,
        copy: bool,
    ) -> Result<SlidesTransaction, EditError> {
        let n = self.slides.len();
        if slot > n {
            return Err(EditError::UnknownPlace(slot));
        }
        let first = *indices.first().ok_or(EditError::UnknownPlace(0))?;
        if let Some(&last) = indices.last().filter(|&&at| at >= n) {
            return Err(EditError::UnknownPlace(last));
        }
        let mut sections = self.sections.to_vec();
        let mut at = slot;
        if !copy {
            at -= indices.range(..slot).count();
            let mut start = 0;
            for group in &mut sections {
                let end = start + group.count;
                group.count -= indices.range(start..end).count();
                start = end;
            }
        }
        if section.is_some() || !sections.is_empty() {
            let target = section.unwrap_or_else(|| crate::section::beside(&sections, at));
            let Some(group) = sections.get(target) else {
                return Err(EditError::UnknownSection(target.saturating_add(1)));
            };
            let start: usize = sections[..target].iter().map(|s| s.count).sum();
            at = at.clamp(start, start + group.count);
            sections[target].count += indices.len();
        }
        if copy {
            let base = self.free_slide().0;
            let mut slides = Vec::with_capacity(indices.len());
            for (offset, &index) in indices.iter().enumerate() {
                let mut slide = self.slides[index].clone();
                slide.id = copy_id(base, offset)?;
                slides.push(slide);
            }
            return Ok(SlidesTransaction::single(
                Phrase::new("Копирование слайдов", "Copy slides"),
                Operation::InsertSlides {
                    at,
                    slides,
                    sections: Some(sections.into()),
                    shows: None,
                },
            )
            .select(Selection::slide(SlideId(base))));
        }
        let mut order: Vec<_> = (0..n).filter(|i| !indices.contains(i)).collect();
        order.splice(at..at, indices.iter().copied());
        let mut steps = Vec::new();
        if *sections != *self.sections || !order.is_sorted() {
            steps.push(Operation::ReorderSlides {
                order,
                sections: sections.into(),
            });
        }
        Ok(
            SlidesTransaction::new(Phrase::new("Перемещение слайдов", "Move slides"), steps)
                .select(Selection::slide(self.slides[first].id)),
        )
    }

    /// Проверяем всю перестановку до первого обмена. Обратная перестановка
    /// возвращает исходные позиции за тот же один проход.
    pub(crate) fn reorder_slides(
        &mut self,
        order: &[usize],
        sections: &Sections,
    ) -> Result<Operation, EditError> {
        if order.len() != self.slides.len() {
            return Err(EditError::UnknownPlace(order.len()));
        }
        self.check_sections(sections, order.len())?;
        let mut inverse = vec![usize::MAX; order.len()];
        for (new, &old) in order.iter().enumerate() {
            let target = inverse.get_mut(old).ok_or(EditError::UnknownPlace(old))?;
            if *target != usize::MAX {
                return Err(EditError::SameNumber);
            }
            *target = new;
        }
        let mut destinations = inverse.clone();
        for index in 0..destinations.len() {
            while destinations[index] != index {
                let next = destinations[index];
                self.slides.swap(index, next);
                destinations.swap(index, next);
            }
        }
        self.renumber();
        Ok(Operation::ReorderSlides {
            order: inverse,
            sections: std::mem::replace(&mut self.sections, sections.clone()),
        })
    }
}
