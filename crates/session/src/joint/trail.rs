//! Как менялся документ участника на его экране.
//!
//! Общий порядок знает только ведущий. Участнику след нужен, чтобы перенести
//! предложение помощника или агента через правки, которые появились, пока
//! предложение готовилось.

use std::collections::VecDeque;

use super::Step;

/// Предложение, которое готовилось дольше, собирают заново.
const MAX_STEPS: usize = 2000;

#[derive(Debug, Clone)]
pub(super) struct Trail<O> {
    edits: VecDeque<Vec<Step<O>>>,
    forgotten: u64,
}

impl<O> Default for Trail<O> {
    fn default() -> Self {
        Self {
            edits: VecDeque::new(),
            forgotten: 0,
        }
    }
}

impl<O: Clone> Trail<O> {
    /// Место, после которого изменений ещё не было.
    pub fn end(&self) -> u64 {
        self.forgotten + self.edits.len() as u64
    }

    pub fn add(&mut self, steps: Vec<Step<O>>) {
        if self.edits.len() == MAX_STEPS {
            self.edits.pop_front();
            self.forgotten += 1;
        }
        self.edits.push_back(steps);
    }

    /// Изменение нельзя описать шагами: прежние места больше не найти.
    pub fn cut(&mut self) {
        self.forgotten = self.end() + 1;
        self.edits.clear();
    }

    pub fn after(&self, place: u64) -> Option<Vec<Step<O>>> {
        let from = usize::try_from(place.checked_sub(self.forgotten)?).ok()?;
        if from > self.edits.len() {
            return None;
        }
        Some(self.edits.iter().skip(from).flatten().cloned().collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn places_before_a_cut_are_lost() {
        let step = Step {
            forward: 1,
            back: -1,
        };
        let mut trail = Trail::default();
        let start = trail.end();
        trail.add(vec![step.clone()]);
        assert_eq!(trail.after(start), Some(vec![step]));
        trail.cut();
        assert_eq!(trail.after(start), None);
        assert_eq!(trail.after(trail.end()), Some(Vec::new()));
        assert_eq!(trail.after(trail.end() + 1), None);
    }
}
