//! Деление длинной ленты на страницы между строками.

use crate::{Area, Drawing, Leaf, Spot, Target};

/// Лист, на который ложится часть ленты.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Frame {
    pub width: f32,
    pub height: f32,
    /// Поля: слева, сверху, снизу. Справа остаётся то, что не заняла лента.
    pub left: f32,
    pub top: f32,
    pub bottom: f32,
}

/// Готовые листы и место на них любой точки ленты.
#[derive(Debug, Clone, Default)]
pub struct Parts {
    pub leaves: Vec<Leaf>,
    /// Верхний край каждой части на ленте.
    starts: Vec<f32>,
    top: f32,
}

impl Parts {
    pub fn spot(&self, y: f32) -> Spot {
        let after = self.starts.partition_point(|start| *start <= y);
        let leaf = after.saturating_sub(1);
        let start = self.starts.get(leaf).copied().unwrap_or(0.0);
        Spot {
            leaf,
            top: (y - start).max(0.0) + self.top,
        }
    }
}

/// Отрезок ленты, который нежелательно резать.
#[derive(Clone, Copy)]
struct Whole {
    from: f32,
    to: f32,
    /// Фон и рамку можно разрезать, если целиком они занимают почти лист.
    is_frame: bool,
}

/// Меньше этой части листа не остаётся пустой ради целой рамки.
const LEAST: f32 = 0.45;
/// Насколько рамка может выйти за разрез, чтобы её линия осталась на листе.
const EDGE: f32 = 1.0;

impl Leaf {
    /// Делит ленту. `keep` — отрезки, которые должны остаться вместе, например
    /// заголовок с началом следующего абзаца.
    pub fn split(&self, frame: Frame, keep: &[(f32, f32)]) -> Parts {
        let room = (frame.height - frame.top - frame.bottom).max(1.0);
        let areas: Vec<Option<Area>> = self.items.iter().map(|item| item.area()).collect();
        let mut wholes: Vec<Whole> = keep
            .iter()
            .map(|(from, to)| Whole {
                from: *from,
                to: *to,
                is_frame: true,
            })
            .collect();
        for (item, area) in self.items.iter().zip(&areas) {
            if let Some(area) = area {
                let is_frame = matches!(item.drawing, Drawing::Contour(_));
                // Рамки соседних ячеек заходят друг на друга на толщину линии.
                let is_tall = area.bottom - area.top > 4.0 * EDGE;
                let edge = if is_frame && is_tall { EDGE } else { 0.0 };
                wholes.push(Whole {
                    from: area.top + edge,
                    to: area.bottom - edge,
                    is_frame,
                });
            }
        }
        wholes.sort_by(|one, other| one.from.total_cmp(&other.from));
        let bottom = areas.iter().flatten().map(|area| area.bottom);
        let bottom = bottom.fold(0.0, f32::max).min(self.height);
        let starts = starts(&wholes, bottom, room);
        let mut parts = Parts {
            leaves: Vec::with_capacity(starts.len()),
            top: frame.top,
            starts,
        };
        for _ in &parts.starts {
            parts.leaves.push(Leaf {
                width: frame.width,
                height: frame.height,
                ..Leaf::default()
            });
        }
        self.fill(&mut parts, &areas, frame, bottom.max(1.0));
        parts
    }

    fn fill(&self, parts: &mut Parts, areas: &[Option<Area>], frame: Frame, bottom: f32) {
        let end = |parts: &Parts, leaf: usize| {
            let next = parts.starts.get(leaf + 1).copied();
            next.unwrap_or(bottom + 1.0)
        };
        for (item, area) in self.items.iter().zip(areas) {
            let Some(area) = area else { continue };
            let first = parts.spot(area.top).leaf;
            for leaf in first..parts.starts.len() {
                let (from, to) = (parts.starts[leaf], end(parts, leaf));
                if from >= area.bottom {
                    break;
                }
                let mut part = item.moved(frame.left, frame.top - from);
                // Выступ линии на волос не повторяется на соседнем листе.
                let seen = area.bottom.min(to) - area.top.max(from);
                if seen < 1.5 * EDGE && area.bottom - area.top > 2.0 * EDGE {
                    continue;
                }
                if area.top < from - EDGE || area.bottom > to + EDGE {
                    let slice = Area {
                        left: 0.0,
                        top: frame.top - EDGE,
                        right: frame.width,
                        bottom: frame.top + to - from + EDGE,
                    };
                    part.clip = Some(part.clip.map_or(slice, |clip| clip.overlap(slice)));
                }
                parts.leaves[leaf].items.push(part);
            }
        }
        for link in &self.links {
            let spot = parts.spot(link.area.top);
            let from = parts.starts[spot.leaf];
            let mut link = link.clone();
            link.area = link.area.moved(frame.left, frame.top - from);
            if let Target::Spot(target) = &mut link.target {
                *target = parts.spot(target.top);
            }
            parts.leaves[spot.leaf].links.push(link);
        }
    }
}

/// Верхние края частей. Хотя бы одна есть всегда.
fn starts(wholes: &[Whole], bottom: f32, room: f32) -> Vec<f32> {
    let mut starts = vec![0.0_f32];
    let mut first = 0;
    let mut start = 0.0;
    while bottom - start > room {
        while wholes.get(first).is_some_and(|whole| whole.from < start) {
            first += 1;
        }
        let limit = start + room;
        let near = wholes[first..].iter();
        let near: Vec<&Whole> = near.take_while(|whole| whole.from < limit).collect();
        let cut = |with_frames: bool| {
            // Разрез поднимается, пока что-нибудь пересекает.
            let mut cut = limit;
            for whole in near.iter().rev() {
                if (with_frames || !whole.is_frame) && whole.to > cut + 0.01 {
                    cut = cut.min(whole.from);
                }
            }
            // Элементы упорядочены по верху, но выше разреза может остаться
            // длинный, начатый раньше: проверка идёт до устойчивого места.
            loop {
                let crossed = near.iter().filter(|whole| {
                    (with_frames || !whole.is_frame)
                        && whole.from < cut - 0.01
                        && whole.to > cut + 0.01
                });
                match crossed.map(|whole| whole.from).reduce(f32::min) {
                    Some(from) => cut = from,
                    None => return cut,
                }
            }
        };
        let mut next = cut(true);
        if next < start + room * LEAST {
            next = cut(false);
        }
        if next < start + room * 0.05 {
            // Рисунок выше листа приходится резать.
            next = limit;
        }
        start = next;
        starts.push(start);
    }
    starts
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Contour, Item, Step};

    fn band(from: f32, to: f32) -> Item {
        let steps = vec![
            Step::Move([0.0, from]),
            Step::Line([10.0, from]),
            Step::Line([10.0, to]),
            Step::Line([0.0, to]),
            Step::Close,
        ];
        Item {
            clip: None,
            drawing: Drawing::Contour(Contour {
                steps,
                fill: Some([0, 0, 0, 255]),
                stroke: None,
            }),
        }
    }

    const FRAME: Frame = Frame {
        width: 50.0,
        height: 120.0,
        left: 5.0,
        top: 10.0,
        bottom: 10.0,
    };

    fn tape(items: Vec<Item>) -> Leaf {
        Leaf {
            width: 40.0,
            height: 1000.0,
            items,
            links: Vec::new(),
        }
    }

    #[test]
    fn cuts_between_rows() {
        let rows = (0..12).map(|row| band(row as f32 * 30.0, row as f32 * 30.0 + 20.0));
        let parts = tape(rows.collect()).split(FRAME, &[]);
        assert_eq!(parts.leaves.len(), 4);
        assert!(parts.leaves.iter().all(|leaf| leaf.items.len() == 3));
        assert!(
            parts
                .leaves
                .iter()
                .flat_map(|leaf| &leaf.items)
                .all(|item| item.clip.is_none())
        );
        let spot = parts.spot(95.0);
        // Разрез проходит сразу под верхней линией рамки.
        assert_eq!((spot.leaf, spot.top), (1, 14.0));
    }

    #[test]
    fn keeps_heading_with_text_and_cuts_tall_boxes() {
        let heading = vec![band(0.0, 70.0), band(75.0, 90.0), band(100.0, 120.0)];
        let parts = tape(heading).split(FRAME, &[(75.0, 120.0)]);
        assert_eq!(parts.leaves[0].items.len(), 1);
        assert_eq!(parts.leaves[1].items.len(), 2);
        let parts = tape(vec![band(0.0, 250.0)]).split(FRAME, &[]);
        assert_eq!(parts.leaves.len(), 3);
        assert!(parts.leaves.iter().all(|leaf| leaf.items[0].clip.is_some()));
    }

    #[test]
    fn empty_tape_gives_one_leaf() {
        assert_eq!(tape(Vec::new()).split(FRAME, &[]).leaves.len(), 1);
    }
}
