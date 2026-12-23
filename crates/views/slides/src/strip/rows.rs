//! Заголовки добавляют высоту к прежнему шагу миниатюр. Для длинной
//! презентации храним только начала секций, без списка всех прямоугольников.

use ro_slides::Presentation;

use super::GAP;

pub(super) const HEADING: f32 = 26.0;

pub(super) struct Rows {
    starts: Vec<usize>,
    step: f32,
    count: usize,
}

impl Rows {
    pub fn new(deck: &Presentation, step: f32) -> Self {
        let mut start = 0;
        let starts = deck
            .sections
            .iter()
            .map(|section| {
                let at = start;
                start += section.count;
                at
            })
            .collect();
        Self {
            starts,
            step,
            count: deck.slides.len(),
        }
    }

    pub fn heading(&self, section: usize) -> f32 {
        self.starts[section] as f32 * self.step + section as f32 * HEADING
    }

    pub fn top(&self, index: usize) -> f32 {
        let above = self.starts.partition_point(|&start| start <= index);
        GAP + self.step * index as f32 + above as f32 * HEADING
    }

    /// Секция под указателем и промежуток внутри неё. Пустая секция
    /// принимает слайды на своём заголовке.
    pub fn place(&self, y: f32) -> (usize, Option<usize>) {
        let slot = self.slot(y);
        let (mut low, mut high) = (0, self.starts.len());
        while low < high {
            let mid = low + (high - low) / 2;
            match self.heading(mid) <= y {
                true => low = mid + 1,
                false => high = mid,
            }
        }
        if self.starts.is_empty() {
            return (slot, None);
        }
        let section = low.saturating_sub(1);
        let end = self.starts.get(section + 1).copied();
        let end = end.unwrap_or(self.count);
        (slot.clamp(self.starts[section], end), Some(section))
    }

    /// Высота отметки в этом промежутке.
    pub fn mark(&self, (slot, section): (usize, Option<usize>)) -> f32 {
        match section {
            Some(section) if self.starts[section] == slot => {
                self.heading(section) + HEADING + GAP / 2.0
            }
            Some(_) => self.top(slot - 1) + self.step - GAP / 2.0,
            None => self.top(slot) - GAP / 2.0,
        }
    }

    /// Промежуток перед первой миниатюрой с центром ниже указателя.
    pub fn slot(&self, y: f32) -> usize {
        let mut low = 0;
        let mut high = self.count;
        while low < high {
            let mid = low + (high - low) / 2;
            if self.top(mid) + (self.step - GAP) / 2.0 <= y {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        low
    }
}
