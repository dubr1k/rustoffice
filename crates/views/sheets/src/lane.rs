//! Строки или столбцы на экране: закреплённая часть и прокручиваемая.

use std::ops::Range;

use ro_grid::Axis;

#[derive(Debug, Clone)]
pub(crate) struct Lane {
    pub axis: Axis,
    /// Сколько первых строк или столбцов закреплено.
    pub frozen: u32,
    /// Прокрутка незакреплённой части.
    pub scroll: f64,
    /// Видимая длина вместе с закреплённой частью.
    pub view: f64,
}

/// Непрерывный участок видимых номеров и место, которое ему отведено.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Span {
    pub indices: Range<u32>,
    pub from: f64,
    pub to: f64,
}

impl Default for Lane {
    fn default() -> Self {
        Self {
            axis: Axis::new(1, 1.0, []),
            frozen: 0,
            scroll: 0.0,
            view: 0.0,
        }
    }
}

impl Lane {
    /// Длина закреплённой части. Больше половины окна она не занимает, иначе
    /// до остальных ячеек нельзя добраться.
    pub fn frozen_size(&self) -> f64 {
        self.axis.start(self.frozen).min(self.view * 0.8)
    }

    /// Начало строки или столбца от края сетки.
    pub fn place(&self, index: u32) -> f64 {
        let start = self.axis.start(index);
        match index < self.frozen {
            true => start,
            false => start - self.scroll,
        }
    }

    pub fn at(&self, position: f64) -> u32 {
        match position < self.frozen_size() {
            true => self.axis.at(position),
            false => self.axis.at(position + self.scroll),
        }
    }

    /// Номер и отступ внутри него. Место левее показанной части считается от
    /// начала листа.
    pub fn corner(&self, position: f64) -> (u32, f64) {
        let is_frozen = self.frozen > 0 && position < self.frozen_size();
        let shift = if is_frozen { 0.0 } else { self.scroll };
        let place = (position + shift).max(0.0);
        let index = self.axis.at(place);
        (index, (place - self.axis.start(index)).max(0.0))
    }

    /// Номер и доля ячейки под указателем. Размеры округляются по
    /// отдельности, поэтому умножение общей прокрутки даёт ошибку.
    pub fn zoom_pin(&self, screen: f64) -> (u32, f64) {
        let (index, inside) = self.corner(screen.max(self.frozen_size()));
        let size = self.axis.size(index);
        (index, if size > 0. { inside / size } else { 0. })
    }

    pub fn restore_pin(&mut self, screen: f64, (index, fraction): (u32, f64)) {
        let at = self.axis.start(index) + fraction * self.axis.size(index);
        self.scroll = at - screen.max(self.frozen_size());
        self.clamp();
    }

    pub fn spans(&self) -> Vec<Span> {
        let edge = self.frozen_size();
        let mut spans = Vec::with_capacity(2);
        if edge > 0.0 {
            spans.push(Span {
                indices: self.axis.visible(0.0, edge - 0.01),
                from: 0.0,
                to: edge,
            });
        }
        let from = edge + self.scroll;
        let to = self.view + self.scroll;
        if to > from {
            spans.push(Span {
                indices: self.axis.visible(from, to),
                from: edge,
                to: self.view,
            });
        }
        spans
    }

    /// Номера с размерами для заголовков. У всех строк или столбцов
    /// подряд с нулевым размером одна граница. Оставляем первый номер
    /// для её отметки и сразу переходим на следующий видимый.
    pub fn boundaries(&self, mut indices: Range<u32>) -> impl Iterator<Item = (u32, f64)> + '_ {
        std::iter::from_fn(move || {
            let index = indices.next()?;
            let size = self.axis.size(index);
            if size <= 0.0 {
                let after = self.axis.at(self.axis.start(index));
                // За последним видимым номером at() возвращает конец оси.
                // Не зацикливаемся и не рисуем вторую черту у скрытого хвоста.
                if after >= self.axis.count().saturating_sub(1) && self.axis.size(after) <= 0.0 {
                    indices.start = indices.end;
                } else {
                    indices.start = indices.start.max(after);
                }
            }
            Some((index, size))
        })
    }

    /// Обход ячеек исключает и сами отметки скрытых участков.
    pub fn visible(&self, indices: Range<u32>) -> impl Iterator<Item = u32> + '_ {
        self.boundaries(indices)
            .filter_map(|(index, size)| (size > 0.0).then_some(index))
    }

    /// Прокручивает, чтобы строка или столбец были видны целиком.
    pub fn reveal(&mut self, index: u32) {
        if index < self.frozen {
            return;
        }
        let edge = self.frozen_size();
        let start = self.axis.start(index) - edge;
        let view = self.view - edge;
        self.scroll = ro_grid::reveal(self.scroll, view, start, self.axis.size(index));
        self.clamp();
    }

    pub fn clamp(&mut self) {
        let limit = (self.axis.total() - self.view).max(0.0);
        self.scroll = self.scroll.clamp(0.0, limit);
    }

    /// Ближайший видимый номер в указанную сторону, включая сам `index`.
    pub fn visible_from(&self, index: u32, forward: bool) -> u32 {
        let mut current = index.min(self.axis.count().saturating_sub(1));
        while self.axis.size(current) <= 0.0 {
            let next = match forward {
                true => current
                    .checked_add(1)
                    .filter(|next| *next < self.axis.count()),
                false => current.checked_sub(1),
            };
            let Some(next) = next else { return index };
            current = next;
        }
        current
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane() -> Lane {
        Lane {
            axis: Axis::new(1000, 20.0, [(3, 0.0)]),
            frozen: 2,
            scroll: 400.0,
            view: 200.0,
        }
    }

    #[test]
    fn pinch_respects_hidden_rows_and_the_frozen_boundary() {
        for screen in [10., 125.] {
            let mut rows = lane();
            let pin = rows.zoom_pin(screen);
            rows.axis = Axis::new(1000, 31., [(3, 0.)]);
            rows.restore_pin(screen, pin);
            assert_eq!(rows.zoom_pin(screen), pin);
            assert_eq!(rows.place(1), 31.);
        }
    }

    #[test]
    fn frozen_part_does_not_scroll() {
        let lane = lane();
        assert_eq!((lane.at(10.0), lane.at(30.0)), (0, 1));
        // Строка 3 скрыта, поэтому номера сдвинуты на одну.
        assert_eq!(lane.at(45.0), 23);
        assert_eq!(lane.place(1), 20.0);
        assert_eq!(lane.place(23), 40.0);
        let spans = lane.spans();
        assert_eq!(spans[0].indices, 0..2);
        assert_eq!(spans[1].indices.start, 23);
    }

    #[test]
    fn reveal_stops_under_the_frozen_part() {
        let mut lane = lane();
        lane.reveal(10);
        assert_eq!(lane.place(10), lane.frozen_size());
        lane.reveal(500);
        assert_eq!(lane.place(500) + 20.0, lane.view);
        lane.reveal(0);
        assert_eq!(lane.place(500) + 20.0, lane.view);
        assert_eq!(
            (lane.visible_from(3, true), lane.visible_from(3, false)),
            (4, 2)
        );
    }

    #[test]
    fn only_the_first_hidden_index_marks_each_gap() {
        let lane = Lane {
            axis: Axis::new(
                100_000,
                20.0,
                (1..99_997).chain(99_998..100_000).map(|row| (row, 0.0)),
            ),
            ..Lane::default()
        };
        let marks: Vec<_> = lane.boundaries(0..100_000).collect();
        assert_eq!(marks, [(0, 20.), (1, 0.), (99_997, 20.), (99_998, 0.)]);
        assert_eq!(lane.visible(0..100_000).collect::<Vec<_>>(), [0, 99_997]);
        assert_eq!(lane.visible(20..50_000).count(), 0);
        assert_eq!(lane.visible(99_970..99_998).next(), Some(99_997));
    }
}
