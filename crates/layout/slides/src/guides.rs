use crate::Rect;
mod sizing;
mod spacing;

/// Линия, по которой выровнялась фигура.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Guide {
    /// Вертикальная линия с указанной координатой X.
    Vertical(f64),
    /// Горизонтальная линия с указанной координатой Y.
    Horizontal(f64),
    /// Пара одинаковых интервалов вдоль одной оси.
    Spacing {
        vertical: bool,
        across: f64,
        gaps: [(f64, f64); 2],
    },
}

/// Поправка к перемещению и показанные направляющие.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Snap {
    pub dx: f64,
    pub dy: f64,
    pub guides: Vec<Guide>,
}

/// Притягивает края и середину фигуры к слайду и соседним фигурам.
pub fn snap(moving: &Rect, others: &[Rect], slide: (f64, f64), tolerance: f64) -> Snap {
    Alignments {
        others,
        slide,
        tolerance,
        custom: &[],
    }
    .moving(moving)
}

pub struct Alignments<'a> {
    pub others: &'a [Rect],
    pub slide: (f64, f64),
    pub tolerance: f64,
    pub custom: &'a [Guide],
}

impl Alignments<'_> {
    fn nearest(&self, own: &[f64], horizontal: bool) -> Option<(f64, f64)> {
        let lines = |start: f64, size: f64| [start, start + size / 2., start + size];
        let slide = self.slide;
        let page = Rect {
            width: slide.0,
            height: slide.1,
            ..Rect::default()
        };
        let custom = self.custom.iter().filter_map(|guide| match guide {
            Guide::Vertical(x) if !horizontal => Some(*x),
            Guide::Horizontal(y) if horizontal => Some(*y),
            _ => None,
        });
        let axes = self.others.iter().chain([&page]).flat_map(|area| {
            if horizontal {
                lines(area.y, area.height)
            } else {
                lines(area.x, area.width)
            }
        });
        nearest(own, custom.chain(axes), self.tolerance)
    }

    pub fn moving(&self, moving: &Rect) -> Snap {
        let lines = |start: f64, size: f64| [start, start + size / 2., start + size];
        let x = self.nearest(&lines(moving.x, moving.width), false);
        let y = self.nearest(&lines(moving.y, moving.height), true);
        let (others, tolerance) = (self.others, self.tolerance);
        let mut output = Snap::default();
        for (vertical, alignment, offset) in [(false, x, &mut output.dx), (true, y, &mut output.dy)]
        {
            let limit = alignment.map_or(tolerance, |(d, _)| d.abs());
            let gap = spacing::find(moving, others, vertical, limit);
            // Более точная привязка важнее. При совпадении показываем обе подсказки.
            if let Some((delta, line)) = alignment
                && gap.as_ref().is_none_or(|g| g.delta == delta)
            {
                *offset = delta;
                output.guides.push(if vertical {
                    Guide::Horizontal(line)
                } else {
                    Guide::Vertical(line)
                });
            }
            if let Some(gap) = gap {
                *offset = gap.delta;
                output.guides.push(Guide::Spacing {
                    vertical,
                    across: gap.across,
                    gaps: gap.gaps,
                });
            }
        }
        output
    }
}

fn nearest(own: &[f64], lines: impl Iterator<Item = f64>, tolerance: f64) -> Option<(f64, f64)> {
    lines
        .flat_map(|line| own.iter().map(move |place| (line - place, line)))
        .filter(|(delta, _)| delta.abs() <= tolerance)
        .min_by(|a, b| a.0.abs().total_cmp(&b.0.abs()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shape_sticks_to_neighbours_and_the_middle() {
        let rect = |x, y, width, height| Rect {
            x,
            y,
            width,
            height,
        };
        let neighbour = rect(200.0, 300.0, 80.0, 40.0);
        let found = snap(
            &rect(203.0, 100.0, 50.0, 20.0),
            &[neighbour],
            (960.0, 540.0),
            5.0,
        );
        assert_eq!((found.dx, found.dy), (-3.0, 0.0));
        assert_eq!(found.guides, [Guide::Vertical(200.0)]);
        let middle = snap(&rect(429.0, 258.0, 100.0, 20.0), &[], (960.0, 540.0), 5.0);
        assert_eq!((middle.dx, middle.dy), (1.0, 2.0));
        let free = snap(
            &rect(333.0, 111.0, 50.0, 20.0),
            &[neighbour],
            (960.0, 540.0),
            5.0,
        );
        assert_eq!(free, Snap::default());
    }
}

#[cfg(test)]
mod spacing_tests {
    use super::*;
    fn box_at(x: f64, y: f64) -> Rect {
        Rect {
            x,
            y,
            width: 60.,
            height: 30.,
        }
    }
    const PAGE: (f64, f64) = (960., 540.);
    #[test]
    fn equal_gaps_between_objects_and_at_both_ends() {
        for (x, a, b, d) in [
            (203., 100., 300., -3.),
            (97., 200., 300., 3.),
            (298., 100., 200., 2.),
        ] {
            let result = snap(
                &box_at(x, 100.),
                &[box_at(b, 100.), box_at(a, 100.)],
                PAGE,
                5.,
            );
            assert_eq!(result.dx, d);
            assert!(result.guides.contains(&Guide::Spacing {
                vertical: false,
                across: 115.,
                gaps: [(160., 200.), (260., 300.)]
            }));
        }
    }
    #[test]
    fn vertical_gaps_respect_distance_and_row_overlap() {
        let col = [box_at(100., 50.), box_at(100., 250.)];
        let at = |x, y| snap(&box_at(x, y), &col, PAGE, 5.);
        assert_eq!(at(100., 146.).dy, 4.);
        assert_eq!(at(100., 144.).dy, 0.);
        assert_eq!(at(200., 146.).dy, 0.);
        let found = snap(
            &box_at(100., 146.),
            &[col[0], col[1], box_at(500., 145.)],
            PAGE,
            5.,
        );
        assert_eq!(found.dy, -1.);
        assert!(
            !found
                .guides
                .iter()
                .any(|g| matches!(g, Guide::Spacing { .. }))
        );
    }
}
