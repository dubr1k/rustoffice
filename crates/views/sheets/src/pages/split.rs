//! Деление строк или столбцов листа на страницы.

use ro_grid::Axis;

/// Отрезок строк или столбцов на одной странице.
pub(super) type Stretch = (f64, f64);

/// Направление, которое делится.
pub(super) struct Lane<'a> {
    pub axis: &'a Axis,
    /// Сколько помещается на странице.
    pub room: f64,
    /// Повторяемая часть: на страницах после неё она занимает место.
    pub title: Option<Stretch>,
    /// Места, с которых автор начал новую страницу, по возрастанию.
    pub breaks: Vec<f64>,
}

/// Делит отрезок по границам строк или столбцов. Элемент длиннее страницы
/// продолжается на следующей.
pub(super) fn stretches(lane: &Lane<'_>, (start, end): Stretch) -> Vec<Stretch> {
    /// Уже этой доли страницы повторяемая часть места не оставляет.
    const LEAST: f64 = 0.1;
    let whole = lane.room.max(1.0);
    let mut output = Vec::new();
    let mut from = start;
    while from < end - 0.01 {
        let title = lane.title.filter(|title| title.1 <= from + 0.01);
        let taken = title.map_or(0.0, |(from, to)| to - from);
        let room = (whole - taken).max(whole * LEAST);
        let limit = from + room;
        let mut to = if limit >= end {
            end
        } else {
            let edge = lane.axis.start(lane.axis.at(limit + 0.01));
            if edge > from + 0.01 { edge } else { limit }
        };
        let mut breaks = lane.breaks.iter();
        if let Some(own) = breaks.find(|own| **own > from + 0.01 && **own < to) {
            to = *own;
        }
        output.push((from, to));
        from = to;
    }
    output
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(axis: &Axis) -> Lane<'_> {
        Lane {
            axis,
            room: 90.0,
            title: None,
            breaks: Vec::new(),
        }
    }

    #[test]
    fn pages_end_between_rows() {
        let axis = Axis::new(100, 20.0, [(2, 0.0), (5, 150.0)]);
        let found = stretches(&lane(&axis), (0.0, 330.0));
        // Высокая строка не помещается и делится.
        assert_eq!(found[0], (0.0, 80.0));
        assert_eq!(found[1], (80.0, 170.0));
        assert_eq!(found[2], (170.0, 250.0));
        assert_eq!(found.last().unwrap().1, 330.0);
        assert!(stretches(&lane(&axis), (0.0, 0.0)).is_empty());
    }

    #[test]
    fn titles_take_room_and_breaks_are_kept() {
        let axis = Axis::new(100, 20.0, []);
        let own = Lane {
            title: Some((0.0, 20.0)),
            breaks: vec![100.0],
            ..lane(&axis)
        };
        let found = stretches(&own, (0.0, 200.0));
        assert_eq!(
            found,
            [(0.0, 80.0), (80.0, 100.0), (100.0, 160.0), (160.0, 200.0)]
        );
    }
}
