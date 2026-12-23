//! Участки исходного XML с отметками: обсуждения и закладки.

use std::ops::Range;

/// Места спрашивают по порядку документа, поэтому просмотр идёт только вперёд.
pub(crate) struct Spans<K> {
    /// По возрастанию начала.
    items: Vec<(Range<usize>, K)>,
    next: usize,
    open: Vec<usize>,
}

impl<K> Default for Spans<K> {
    fn default() -> Self {
        Self {
            items: Vec::new(),
            next: 0,
            open: Vec::new(),
        }
    }
}

impl<K: Ord + Clone> Spans<K> {
    pub fn new(items: impl IntoIterator<Item = (Range<usize>, K)>) -> Self {
        let mut items: Vec<_> = items.into_iter().collect();
        items.sort_unstable_by(|(a, one), (b, two)| (a.start, one).cmp(&(b.start, two)));
        Self {
            items,
            ..Self::default()
        }
    }

    pub fn items(&self) -> &[(Range<usize>, K)] {
        &self.items
    }

    /// Отметки текста, который начинается в этом месте.
    pub fn covering(&mut self, at: usize) -> Vec<K> {
        while let Some((range, _)) = self.items.get(self.next) {
            if range.start > at {
                break;
            }
            self.open.push(self.next);
            self.next += 1;
        }
        self.open.retain(|index| self.items[*index].0.end > at);
        let marks = self.open.iter().map(|index| self.items[*index].1.clone());
        let mut output: Vec<K> = marks.collect();
        output.sort_unstable();
        output
    }
}
