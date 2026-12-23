//! Видимая часть сетки.
//!
//! В листе больше миллиона строк, поэтому места ячеек вычисляются по списку
//! нестандартных размеров и не хранятся для каждой строки.

use std::ops::Range;

/// Размеры строк или столбцов вдоль одной оси.
#[derive(Debug, Clone, PartialEq)]
pub struct Axis {
    count: u32,
    default: f64,
    /// Номер, его размер и начало. Упорядочены по номеру.
    special: Vec<(u32, f64, f64)>,
}

impl Axis {
    /// `special` перечисляет нестандартные размеры, скрытые имеют размер 0.
    pub fn new(count: u32, default: f64, special: impl IntoIterator<Item = (u32, f64)>) -> Self {
        let mut sizes: Vec<(u32, f64)> = special
            .into_iter()
            .filter(|(index, _)| *index < count)
            .collect();
        sizes.sort_by_key(|(index, _)| *index);
        sizes.dedup_by_key(|(index, _)| *index);
        let mut shift = 0.0;
        let special = sizes.into_iter().map(|(index, size)| {
            let start = f64::from(index) * default + shift;
            shift += size - default;
            (index, size, start)
        });
        Self {
            count,
            default,
            special: special.collect(),
        }
    }

    pub fn count(&self) -> u32 {
        self.count
    }

    /// Начало строки или столбца. Для номера за концом — полная длина оси.
    pub fn start(&self, index: u32) -> f64 {
        let index = index.min(self.count);
        let place = self.special.partition_point(|(known, ..)| *known < index);
        match place.checked_sub(1).map(|last| self.special[last]) {
            Some((known, size, start)) => {
                start + size + f64::from(index - known - 1) * self.default
            }
            None => f64::from(index) * self.default,
        }
    }

    pub fn size(&self, index: u32) -> f64 {
        let found = self
            .special
            .binary_search_by_key(&index, |(known, ..)| *known);
        found.map_or(self.default, |place| self.special[place].1)
    }

    pub fn total(&self) -> f64 {
        self.start(self.count)
    }

    /// Номер под точкой. Точка за краем относится к крайнему номеру.
    pub fn at(&self, position: f64) -> u32 {
        let last = self.count.saturating_sub(1);
        let place = self
            .special
            .partition_point(|(.., start)| *start <= position);
        let found = match place.checked_sub(1).map(|last| self.special[last]) {
            Some((known, size, start)) if position < start + size => known,
            Some((known, size, start)) => {
                (known + 1).saturating_add(self.steps(position - start - size))
            }
            None => self.steps(position),
        };
        found.min(last)
    }

    fn steps(&self, distance: f64) -> u32 {
        if self.default <= 0.0 || distance <= 0.0 {
            return 0;
        }
        (distance / self.default) as u32
    }

    /// Номера, которые хотя бы частично видны между двумя точками.
    pub fn visible(&self, from: f64, to: f64) -> Range<u32> {
        if self.count == 0 || to <= from {
            return 0..0;
        }
        self.at(from)..self.at(to) + 1
    }

    /// Граница, которую можно тянуть рядом с точкой: номер перед ней.
    pub fn edge(&self, position: f64, tolerance: f64) -> Option<u32> {
        let index = self.at(position);
        if self.start(index + 1) - position <= tolerance {
            return Some(index);
        }
        let is_near = position - self.start(index) <= tolerance;
        is_near.then(|| index.checked_sub(1)).flatten()
    }
}

/// Прокрутка, при которой отрезок виден целиком. Лишнего движения нет.
pub fn reveal(scroll: f64, view: f64, start: f64, size: f64) -> f64 {
    if start < scroll || size >= view {
        start
    } else if start + size > scroll + view {
        start + size - view
    } else {
        scroll
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn axis() -> Axis {
        Axis::new(1_048_576, 10.0, [(5, 0.0), (2, 30.0)])
    }

    #[test]
    fn starts_take_special_sizes_into_account() {
        let axis = axis();
        let starts: Vec<f64> = (0..8).map(|index| axis.start(index)).collect();
        assert_eq!(starts, [0.0, 10.0, 20.0, 50.0, 60.0, 70.0, 70.0, 80.0]);
        assert_eq!(axis.total(), 10_485_760.0 + 20.0 - 10.0);
        assert_eq!(
            (axis.size(2), axis.size(3), axis.size(5)),
            (30.0, 10.0, 0.0)
        );
    }

    #[test]
    fn point_finds_its_row_and_back() {
        let axis = axis();
        for index in [0, 1, 2, 3, 4, 6, 7, 1000, 1_048_575] {
            let middle = axis.start(index) + axis.size(index) / 2.0;
            assert_eq!(axis.at(middle), index);
        }
        assert_eq!(axis.at(-5.0), 0);
        assert_eq!(axis.at(1e12), 1_048_575);
        // Скрытую строку точкой не выбрать.
        assert_eq!(axis.at(70.0), 6);
    }

    #[test]
    fn only_visible_rows_are_listed() {
        let axis = axis();
        assert_eq!(axis.visible(15.0, 55.0), 1..4);
        assert_eq!(axis.visible(0.0, 0.0), 0..0);
        assert_eq!(Axis::new(3, 10.0, []).visible(0.0, 500.0), 0..3);
        assert_eq!(Axis::new(0, 10.0, []).visible(0.0, 500.0), 0..0);
    }

    #[test]
    fn edges_and_scrolling() {
        let axis = axis();
        assert_eq!(axis.edge(49.0, 2.0), Some(2));
        assert_eq!(axis.edge(51.0, 2.0), Some(2));
        assert_eq!(axis.edge(35.0, 2.0), None);
        assert_eq!(axis.edge(0.0, 2.0), None);
        assert_eq!(reveal(100.0, 50.0, 120.0, 10.0), 100.0);
        assert_eq!(reveal(100.0, 50.0, 145.0, 10.0), 105.0);
        assert_eq!(reveal(100.0, 50.0, 90.0, 10.0), 90.0);
    }
}
