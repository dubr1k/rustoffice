use std::ops::Range;

use super::Order;

/// Как чужая правка сдвинула места в списке: слайды, фигуры, страницы.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum Places {
    #[default]
    Same,
    Added {
        at: usize,
        count: usize,
    },
    Removed {
        at: usize,
        count: usize,
    },
    /// `to` — место после переноса.
    Moved {
        from: usize,
        to: usize,
    },
    /// Прежние номера в новом порядке.
    Ordered(Vec<usize>),
}

impl Places {
    /// Новое место элемента. `None` — его удалили.
    pub fn item(&self, index: usize) -> Option<usize> {
        Some(match self {
            Self::Same => index,
            Self::Added { at, count } => index + if index >= *at { *count } else { 0 },
            Self::Removed { at, count } => match index {
                index if index < *at => index,
                index if index < at + count => return None,
                index => index - count,
            },
            Self::Moved { from, to } => match index {
                index if index == *from => *to,
                index if index > *from && index <= *to => index - 1,
                index if index < *from && index >= *to => index + 1,
                index => index,
            },
            Self::Ordered(order) => order.iter().position(|old| *old == index).unwrap_or(index),
        })
    }

    /// Новое место вставки перед элементом `index`.
    pub fn gap(&self, index: usize, order: Order) -> usize {
        match self {
            Self::Same => index,
            Self::Added { at, count } => {
                let is_after = index > *at || index == *at && order == Order::Second;
                index + if is_after { *count } else { 0 }
            }
            Self::Removed { at, count } => index - index.saturating_sub(*at).min(*count),
            // Новый элемент остаётся за своим прежним соседом.
            Self::Moved { .. } | Self::Ordered(_) => index
                .checked_sub(1)
                .and_then(|before| self.item(before))
                .map_or(0, |before| before + 1),
        }
    }

    /// Где теперь элементы промежутка: участки с конца, чтобы удалять их по
    /// очереди.
    pub fn items(&self, range: Range<usize>) -> Vec<Range<usize>> {
        let mut all: Vec<usize> = range.filter_map(|index| self.item(index)).collect();
        all.sort_unstable();
        let mut output: Vec<Range<usize>> = Vec::new();
        for index in all {
            match output.last_mut() {
                Some(last) if last.end == index => last.end += 1,
                _ => output.push(index..index + 1),
            }
        }
        output.reverse();
        output
    }
}

#[cfg(test)]
#[allow(clippy::single_range_in_vec_init)]
mod tests {
    use super::*;

    #[test]
    fn items_keep_their_identity() {
        let added = Places::Added { at: 2, count: 3 };
        assert_eq!((added.item(1), added.item(2)), (Some(1), Some(5)));
        assert_eq!(added.gap(2, Order::First), 2);
        assert_eq!(added.gap(2, Order::Second), 5);
        assert_eq!(added.items(1..3), [5..6, 1..2]);
        let removed = Places::Removed { at: 1, count: 2 };
        assert_eq!((removed.item(2), removed.item(3)), (None, Some(1)));
        assert_eq!(removed.gap(2, Order::First), 1);
        let list = ['a', 'b', 'c', 'd'];
        for (from, to) in (0..4).flat_map(|from| (0..4).map(move |to| (from, to))) {
            let mut moved = list.to_vec();
            let item = moved.remove(from);
            moved.insert(to, item);
            let places = Places::Moved { from, to };
            for (index, own) in list.iter().enumerate() {
                assert_eq!(moved[places.item(index).unwrap()], *own);
            }
        }
    }
}
