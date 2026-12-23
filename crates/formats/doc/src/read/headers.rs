//! Колонтитулы разделов.

use ro_manuscript::{Bands, Block};

use super::Reader;
use crate::fib::{Part, place};
use crate::plc::Plc;

/// Первыми записаны разделители сносок, они ни к какому разделу не относятся.
const SEPARATORS: usize = 6;
const KINDS: usize = 6;

impl Reader<'_> {
    pub(super) fn headers(&mut self) {
        let texts = Plc::new(self.slice(place::HEADERS), 0);
        for index in 0..self.manuscript.sections.len() {
            let first = SEPARATORS + index * KINDS;
            let [even, every, even_low, every_low, top, low] =
                std::array::from_fn(|kind| self.band(&texts, first + kind));
            let section = &mut self.manuscript.sections[index];
            section.headers = Bands {
                every,
                first: top,
                even,
            };
            section.footers = Bands {
                every: every_low,
                first: low,
                even: even_low,
            };
        }
    }

    /// Пустой колонтитул значит «как в предыдущем разделе».
    fn band(&mut self, texts: &Plc, index: usize) -> Option<Vec<Block>> {
        let (start, end) = self.within(Part::Headers, texts.range(index)?);
        // Последний знак абзаца служебный.
        let end = end.checked_sub(1).filter(|end| *end >= start)?;
        Some(self.story((start, end), None))
    }
}
