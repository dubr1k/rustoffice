//! Расстановка миниатюр: строки сетки, разделённые заголовками секций.
//!
//! Место любой миниатюры вычисляется по её номеру, поэтому кадр обходит
//! секции и видимые слайды, а не всю презентацию.

use std::ops::Range;

use egui::{Pos2, Rect, Vec2, pos2, vec2};
use ro_view_kit::Motion;

/// Промежуток между миниатюрами.
pub(super) const GAP: f32 = 18.0;
/// Высота заголовка секции.
pub(super) const HEADING: f32 = 34.0;
/// Высота пустой секции под заголовком: сюда можно бросить слайд.
const EMPTY: f32 = 40.0;

/// Положение внутри миниатюры до изменения числа столбцов.
#[derive(Clone, Copy)]
pub(super) struct Pin {
    index: usize,
    fraction: f32,
    screen: f32,
}

pub(super) struct Group {
    /// Номер секции. Без секций все слайды лежат в одной группе.
    pub section: Option<usize>,
    pub collapsed: bool,
    pub slides: Range<usize>,
    pub top: f32,
    body: f32,
    pub bottom: f32,
}

impl Group {
    fn has_thumbnails(&self) -> bool {
        !self.collapsed && !self.slides.is_empty()
    }
}

/// Промежуток, в который встанет слайд.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Slot {
    pub section: Option<usize>,
    /// Перед каким слайдом.
    pub index: usize,
    /// Верх отметки.
    pub at: Pos2,
}

pub(super) struct Layout {
    pub columns: usize,
    /// Место номера слева от миниатюры.
    margin: f32,
    pub size: Vec2,
    pub groups: Vec<Group>,
    pub height: f32,
}

impl Layout {
    /// Число слайдов и признак сворачивания каждой секции. Даже свёрнутая
    /// группа занимает свой диапазон номеров, но на экране остаётся заголовок.
    pub fn new(
        width: f32,
        margin: f32,
        size: Vec2,
        count: usize,
        sections: impl ExactSizeIterator<Item = (usize, bool)>,
    ) -> Self {
        let step = margin + size.x + GAP;
        let columns = ((width - GAP) / step).floor().max(1.0) as usize;
        let has_sections = sections.len() > 0;
        let plain = (!has_sections).then_some((count, false));
        let (mut first, mut top) = (0, 0.0);
        let mut groups = Vec::with_capacity(sections.len().max(1));
        for (index, (count, collapsed)) in sections.chain(plain).enumerate() {
            let rows = count.div_ceil(columns);
            let body = top + if has_sections { HEADING } else { GAP };
            let height = match rows {
                0 => EMPTY,
                _ if collapsed => 0.0,
                rows => rows as f32 * (size.y + GAP),
            };
            groups.push(Group {
                section: has_sections.then_some(index),
                collapsed,
                slides: first..first + count,
                top,
                body,
                bottom: body + height,
            });
            first += count;
            top = body + height;
        }
        Self {
            columns,
            margin,
            size,
            groups,
            height: top + GAP,
        }
    }

    fn step(&self) -> Vec2 {
        vec2(self.margin + self.size.x + GAP, self.size.y + GAP)
    }

    fn group_index(&self, slide: usize) -> Option<usize> {
        // Пустые группы не содержат слайдов, но порядок концов не нарушают.
        let at = self
            .groups
            .partition_point(|group| group.slides.end <= slide);
        (at < self.groups.len()).then_some(at)
    }

    pub fn group(&self, slide: usize) -> Option<&Group> {
        self.group_index(slide).map(|at| &self.groups[at])
    }

    pub fn rect(&self, slide: usize) -> Rect {
        let Some(group) = self.group(slide).filter(|group| !group.collapsed) else {
            return Rect::NOTHING;
        };
        let place = slide - group.slides.start;
        let (row, column) = (place / self.columns, place % self.columns);
        let step = self.step();
        let corner = pos2(
            GAP + self.margin + column as f32 * step.x,
            group.body + row as f32 * step.y,
        );
        Rect::from_min_size(corner, self.size)
    }

    /// Слайды развёрнутых секций.
    pub fn unfolded(&self) -> impl Iterator<Item = Range<usize>> {
        let open = self.groups.iter().filter(|group| !group.collapsed);
        open.map(|group| group.slides.clone())
    }

    /// Группы, которые видны хотя бы частью.
    pub fn groups_in(&self, top: f32, bottom: f32) -> &[Group] {
        let first = self.groups.partition_point(|group| group.bottom < top);
        let last = self.groups.partition_point(|group| group.top <= bottom);
        &self.groups[first..last.max(first)]
    }

    /// Слайды группы, которые видны хотя бы частью.
    pub fn slides_in(&self, group: &Group, top: f32, bottom: f32) -> Range<usize> {
        let step = self.step().y;
        let row = |y: f32| ((y - group.body) / step).floor().max(0.0) as usize;
        let place = |row: usize| (group.slides.start + row * self.columns).min(group.slides.end);
        if group.collapsed || bottom < group.body {
            return group.slides.start..group.slides.start;
        }
        place(row(top))..place(row(bottom) + 1)
    }

    /// В поле справа от сетки ориентируемся на ближайшую миниатюру ряда.
    /// Область попадания для обычного щелчка остаётся прежней.
    pub fn zoom_pin(&self, top: f32, screen: Pos2) -> Option<Pin> {
        let at = screen + vec2(0., top);
        let group = self.groups_in(at.y, at.y).first()?;
        let index = self.slides_in(group, at.y, at.y).min_by(|a, b| {
            self.rect(*a)
                .distance_sq_to_pos(at)
                .total_cmp(&self.rect(*b).distance_sq_to_pos(at))
        })?;
        let before = self.rect(index);
        let y = at.y.clamp(before.top(), before.bottom());
        Some(Pin {
            index,
            fraction: (y - before.top()) / before.height(),
            screen: y - top,
        })
    }

    pub fn zoom_scroll(&self, pin: Pin) -> Option<f32> {
        let after = self.rect(pin.index);
        after
            .is_positive()
            .then(|| after.top() + pin.fraction * after.height() - pin.screen)
    }

    pub fn slide_at(&self, point: Pos2) -> Option<usize> {
        let group = self.groups_in(point.y, point.y).first()?;
        let mut seen = self.slides_in(group, point.y, point.y);
        seen.find(|slide| self.rect(*slide).contains(point))
    }

    /// Ближайший промежуток. За краями сетки берётся её край.
    pub fn slot(&self, point: Pos2) -> Option<Slot> {
        let at = self.groups.partition_point(|group| group.bottom <= point.y);
        let group = self.groups.get(at).or(self.groups.last())?;
        // Нет видимого промежутка для вставки. Пустая секция, напротив,
        // оставляет под заголовком место для перетаскивания.
        if group.collapsed {
            return None;
        }
        let step = self.step();
        let count = group.slides.len();
        let rows = count.div_ceil(self.columns).max(1);
        let row = ((point.y - group.body) / step.y).floor().max(0.0) as usize;
        let row = row.min(rows - 1);
        // Отметка стоит посередине промежутка и не задевает номер.
        let left = GAP / 2.0;
        let column = ((point.x - left) / step.x).round().max(0.0) as usize;
        let full = count - (row * self.columns).min(count);
        let column = column.min(self.columns.min(full));
        Some(Slot {
            section: group.section,
            index: group.slides.start + row * self.columns + column,
            at: pos2(
                left + column as f32 * step.x,
                group.body + row as f32 * step.y,
            ),
        })
    }

    /// Tab проходит по секциям, включая свёрнутые. Из пустой нечего выбирать.
    pub fn next_section(&self, slide: usize, back: bool) -> Option<usize> {
        let at = self.group(slide)?.section?;
        let count = self.groups.len();
        let mut others = (1..count).map(|step| {
            let offset = if back { count - step } else { step };
            &self.groups[(at + offset) % count]
        });
        others
            .find(|group| !group.slides.is_empty())
            .map(|group| group.slides.start)
    }

    /// Слайд, к которому ведёт клавиша. `page` — видимая высота.
    pub fn walk(&self, slide: usize, motion: Motion, page: f32) -> usize {
        let mut visible = self.groups.iter().filter(|group| group.has_thumbnails());
        let rows = (page / self.step().y).floor().max(1.0) as usize;
        let repeat = |down| (0..rows).fold(slide, |slide, _| self.row(slide, down));
        match motion {
            Motion::Left | Motion::WordLeft => self.adjacent(slide, false),
            Motion::Right | Motion::WordRight => self.adjacent(slide, true),
            Motion::Up => self.row(slide, false),
            Motion::Down => self.row(slide, true),
            Motion::PageUp => repeat(false),
            Motion::PageDown => repeat(true),
            Motion::Start | Motion::LineStart => {
                visible.next().map_or(slide, |group| group.slides.start)
            }
            Motion::End | Motion::LineEnd => visible
                .next_back()
                .map_or(slide, |group| group.slides.end - 1),
        }
    }

    fn adjacent(&self, slide: usize, forward: bool) -> usize {
        let Some(at) = self.group_index(slide) else {
            return slide;
        };
        let group = &self.groups[at];
        let visible = |group: &&Group| group.has_thumbnails();
        if forward {
            if !group.collapsed && slide + 1 < group.slides.end {
                return slide + 1;
            }
            self.groups[at + 1..]
                .iter()
                .find(visible)
                .map_or(slide, |group| group.slides.start)
        } else {
            if !group.collapsed && slide > group.slides.start {
                return slide - 1;
            }
            self.groups[..at]
                .iter()
                .rev()
                .find(visible)
                .map_or(slide, |group| group.slides.end - 1)
        }
    }

    /// Слайд строкой выше или ниже, в том числе в соседней секции.
    fn row(&self, slide: usize, down: bool) -> usize {
        let Some(at) = self.group_index(slide) else {
            return slide;
        };
        if self.groups[at].collapsed {
            return self.adjacent(slide, down);
        }
        let slides = &self.groups[at].slides;
        let place = slide - slides.start;
        let (row, column) = (place / self.columns, place % self.columns);
        let last = (slides.len() - 1) / self.columns;
        let has_slides = |group: &&Group| group.has_thumbnails();
        match down {
            true if row < last => (slide + self.columns).min(slides.end - 1),
            false if row > 0 => slide - self.columns,
            true => {
                let next = self.groups[at + 1..].iter().find(has_slides);
                next.map_or(slide, |group| {
                    (group.slides.start + column).min(group.slides.end - 1)
                })
            }
            false => {
                let next = self.groups[..at].iter().rev().find(has_slides);
                next.map_or(slide, |group| {
                    let row = (group.slides.len() - 1) / self.columns * self.columns;
                    (group.slides.start + row + column).min(group.slides.end - 1)
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Три столбца: шаг 100 по горизонтали и 60 по вертикали.
    fn layout(count: usize, sections: Option<Vec<usize>>) -> Layout {
        let size = vec2(62.0, 42.0);
        let sections = sections
            .unwrap_or_default()
            .into_iter()
            .map(|count| (count, false));
        Layout::new(330.0, 20.0, size, count, sections)
    }

    #[test]
    fn arrows_cross_sections_and_skip_empty_ones() {
        // 0 1 2 / 3 4 | пусто | 5 / 6…
        let layout = layout(9, Some(vec![5, 0, 1, 3]));
        assert_eq!(layout.columns, 3);
        let walk = |slide, motion| layout.walk(slide, motion, 60.0);
        assert_eq!(walk(1, Motion::Down), 4);
        assert_eq!(walk(2, Motion::Down), 4);
        assert_eq!(walk(4, Motion::Down), 5);
        assert_eq!(walk(5, Motion::Up), 3);
        assert_eq!(walk(5, Motion::Down), 6);
        assert_eq!(walk(8, Motion::Up), 5);
        assert_eq!(walk(8, Motion::Down), 8);
        assert_eq!(walk(8, Motion::Right), 8);
        assert_eq!(walk(0, Motion::Up), 0);
        assert_eq!(walk(5, Motion::Start), 0);
        assert_eq!(walk(0, Motion::End), 8);
        assert_eq!(layout.walk(0, Motion::PageDown, 120.0), 5);
    }

    #[test]
    fn folded_sections_keep_numbers_but_have_no_rows_or_drop_slots() {
        // 0 | 1 2 | пусто | 3…3002 | 3003 3004 | 3005. Края и середина свёрнуты.
        let groups = [
            (1, true),
            (2, false),
            (0, false),
            (3000, true),
            (2, false),
            (1, true),
        ];
        let layout = Layout::new(330.0, 20.0, vec2(62.0, 42.0), 3006, groups.into_iter());
        let walk = |slide, motion| layout.walk(slide, motion, 60.0);
        assert_eq!(walk(3003, Motion::Start), 1);
        assert_eq!(walk(1, Motion::End), 3004);
        assert_eq!(walk(1, Motion::Left), 1);
        assert_eq!(walk(2, Motion::Right), 3003);
        assert_eq!(walk(3003, Motion::Left), 2);
        assert_eq!(walk(3004, Motion::Right), 3004);
        assert_eq!(walk(2, Motion::Down), 3004);
        assert_eq!(walk(3004, Motion::PageUp), 2);
        assert_eq!(layout.next_section(2, false), Some(3));
        assert_eq!(layout.next_section(0, true), Some(3005));
        let folded = &layout.groups[3];
        assert_eq!(folded.bottom - folded.top, HEADING);
        assert!(layout.slides_in(folded, 0.0, layout.height).is_empty());
        assert_eq!(layout.rect(123), Rect::NOTHING);
        let header = pos2(100.0, folded.top + 10.0);
        assert_eq!(layout.slide_at(header), None);
        assert_eq!(layout.slot(header), None);
        assert_eq!(
            layout.slot(layout.rect(3003).left_center()).unwrap().index,
            3003
        );
    }

    #[test]
    fn pinch_preserves_the_thumbnail_row_across_column_changes() {
        let old = layout(40, None);
        let new = Layout::new(330., 20., vec2(124., 84.), 40, std::iter::empty());
        assert_ne!(old.columns, new.columns);
        let at = old.rect(13).center() - vec2(0., 130.);
        let pin = old.zoom_pin(130., at).unwrap();
        let top = new.zoom_scroll(pin).unwrap();
        assert_eq!(new.rect(13).center().y - top, at.y);
        assert_eq!(old.zoom_scroll(pin), Some(130.));
        assert_eq!(old.zoom_scroll(new.zoom_pin(top, at).unwrap()), Some(130.));
    }

    #[test]
    fn every_place_has_one_slot() {
        let layout = layout(5, Some(vec![2, 0, 3]));
        for slide in 0..5 {
            let rect = layout.rect(slide);
            assert_eq!(layout.slide_at(rect.center()), Some(slide));
            let before = layout.slot(rect.left_center()).unwrap();
            let after = layout.slot(rect.right_center()).unwrap();
            assert_eq!((before.index, after.index), (slide, slide + 1));
            assert_eq!(before.section, Some(if slide < 2 { 0 } else { 2 }));
        }
        let empty = &layout.groups[1];
        let slot = layout.slot(pos2(300.0, empty.bottom - 5.0)).unwrap();
        assert_eq!((slot.section, slot.index), (Some(1), 2));
        assert_eq!(layout.slot(pos2(900.0, 9000.0)).unwrap().index, 5);
        assert_eq!(layout.slot(pos2(-9.0, -9.0)).unwrap().index, 0);
    }

    #[test]
    fn only_a_screenful_is_visited() {
        let layout = layout(30_000, None);
        let (top, bottom) = (300_000.0, 300_600.0);
        let groups = layout.groups_in(top, bottom);
        assert_eq!(groups.len(), 1);
        let seen = layout.slides_in(&groups[0], top, bottom);
        assert!((30..=33).contains(&seen.len()), "{seen:?}");
        assert!(seen.clone().all(|slide| {
            let rect = layout.rect(slide);
            rect.top() < bottom && rect.bottom() + GAP > top
        }));
        let many = self::layout(0, Some(vec![0; 10_000]));
        assert!(many.groups_in(5_000.0, 5_600.0).len() < 12);
    }
}
