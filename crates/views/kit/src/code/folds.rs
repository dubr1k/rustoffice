//! Диапазоны логических строк, скрытые в данном виде. Заголовок остаётся
//! видимым. При открытии внешнего блока сохраняем свёртки внутри него.
use std::collections::BTreeMap;
use std::ops::Range;

#[derive(Default)]
pub struct Folds {
    closed: BTreeMap<usize, usize>,
    hidden: Vec<Range<usize>>,
}

impl Folds {
    pub fn hidden(&self) -> &[Range<usize>] {
        &self.hidden
    }
    pub fn end(&self, header: usize) -> Option<usize> {
        self.closed.get(&header).copied()
    }

    pub fn owner(&self, line: usize) -> Option<usize> {
        self.covering(line).map(|range| range.start - 1)
    }

    pub fn covering(&self, line: usize) -> Option<&Range<usize>> {
        let i = self.hidden.partition_point(|r| r.end <= line);
        let range = self.hidden.get(i)?;
        range.contains(&line).then_some(range)
    }

    pub fn toggle(&mut self, header: usize, last: usize) {
        if self.closed.remove(&header).is_none() && last > header {
            // Границы по скобкам и по отступам могут пересекаться. Оставляем
            // вложенные блоки, убираем пересечение с новым диапазоном.
            self.closed.retain(|&start, end| {
                *end < header
                    || start > last
                    || (start < header && *end >= last)
                    || (start > header && *end <= last)
            });
            self.closed.insert(header, last);
        }
        self.rebuild();
    }

    pub fn clear(&mut self) {
        self.closed.clear();
        self.hidden.clear();
    }

    /// Каретка, выделение, поиск или переход из отладчика.
    pub fn reveal(&mut self, first: usize, last: usize) -> bool {
        let before = self.closed.len();
        self.closed
            .retain(|&start, end| *end < first || start >= last);
        if self.closed.len() != before {
            self.rebuild();
            return true;
        }
        false
    }

    /// Правка раскрывает затронутые блоки и переносит остальные вслед за
    /// текстом. Номера строк считаются с нуля.
    pub fn splice(&mut self, first: usize, removed: usize, added: usize) {
        if self.closed.is_empty() {
            return;
        }
        let after = first + removed;
        let shift = |n: usize| n - after + first + added;
        self.closed = self
            .closed
            .iter()
            .filter_map(|(&head, &last)| {
                if last < first {
                    Some((head, last))
                } else if head >= after {
                    Some((shift(head), shift(last)))
                } else {
                    None
                }
            })
            .collect();
        self.rebuild();
    }

    fn rebuild(&mut self) {
        self.hidden.clear();
        for (&header, &last) in &self.closed {
            if let Some(previous) = self.hidden.last_mut()
                && header < previous.end
            {
                previous.end = previous.end.max(last + 1);
            } else {
                self.hidden.push(header + 1..last + 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn crossing_blocks_cannot_trap_navigation() {
        let mut f = Folds::default();
        f.toggle(1, 3);
        f.toggle(0, 2);
        assert_eq!(f.owner(3), None);
        assert_eq!(f.covering(1), Some(&(1..3)));
        f.toggle(1, 3);
        assert_eq!(f.owner(3), Some(1));
        assert_eq!(f.owner(1), None);
    }
    #[test]
    fn nested_and_adjacent_folds_follow_edits() {
        let mut f = Folds::default();
        f.toggle(2, 4);
        f.toggle(1, 6);
        f.toggle(7, 8);
        assert_eq!(f.hidden(), [2..7, 8..9]);
        assert_eq!(f.owner(7), None);
        assert_eq!(f.owner(3), Some(1));
        f.toggle(1, 6);
        assert_eq!(f.owner(3), Some(2));
        f.splice(0, 1, 3);
        assert_eq!(f.hidden(), [5..7, 10..11]);
        assert!(f.reveal(6, 6));
        assert_eq!(f.end(4), None);
        assert_eq!(f.end(9), Some(10));
        f.splice(8, 3, 1);
        assert!(f.hidden().is_empty());
    }
}
