//! Перемещение и размер выбранной пометки, строки или изображения страницы
//! указателем и стрелками.

use egui::{Color32, CursorIcon, Key, Painter, Pos2, Stroke, StrokeKind, Ui, Vec2, pos2};
use ro_pdf::{Annotation, AnnotationId, AnnotationKind, Part, PdfSession, Point, Reach, Rect};

/// Сторона маркера на экране.
const HANDLE: f32 = 8.0;
/// Наименьшая сторона при растягивании, пункты.
const MIN: f32 = 4.0;

/// Новая рамка выбранного. В документ её записывает окно.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Placed {
    pub rect: Rect,
    /// Шаг стрелкой: подряд они отменяются вместе.
    pub is_step: bool,
}

/// Что можно сдвинуть.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Held {
    Mark(AnnotationId),
    /// Строка или изображение самой страницы.
    Part(Part),
}

/// Выбранное на странице.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Chosen {
    pub page: usize,
    pub held: Held,
    pub rect: Rect,
    pub is_resizable: bool,
    /// За угол сохраняются пропорции.
    is_picture: bool,
}

/// Пометка или часть страницы, которую тянут.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Grip {
    pub page: usize,
    pub held: Held,
    /// За какой край: −1, 0 или 1 по горизонтали и вертикали. Два нуля —
    /// перемещение.
    pub side: (i8, i8),
    start: Point,
    from: Rect,
    /// Рамка под указателем. `None` — ещё не сдвинули.
    pub now: Option<Rect>,
}

/// Выбранное, если его можно сдвинуть.
pub(crate) fn chosen(session: &PdfSession) -> Option<Chosen> {
    let (model, selection) = (session.model(), session.selection());
    if model.read_only.is_some() {
        return None;
    }
    let page = model.pages.get(selection.page)?;
    if let Some(part) = selection.part {
        let is_image = matches!(part, Part::Image(_));
        return Some(Chosen {
            page: selection.page,
            held: Held::Part(part),
            rect: page.part_rect(part)?,
            is_resizable: is_image,
            is_picture: is_image,
        });
    }
    let id = selection.annotation?;
    let mark = page.annotations.iter().find(|mark| mark.id == id)?;
    (mark.reach() != Reach::Fixed).then_some(Chosen {
        page: selection.page,
        held: Held::Mark(id),
        rect: mark.rect,
        is_resizable: mark.reach() == Reach::Resize,
        is_picture: mark.kind == AnnotationKind::Stamp,
    })
}

/// Допустимая рамка для нового места.
fn placed(session: &PdfSession, chosen: &Chosen, rect: Rect) -> Option<Rect> {
    let page = session.model().pages.get(chosen.page)?;
    match chosen.held {
        Held::Part(part) => page.part_place(part, rect).ok(),
        Held::Mark(id) => {
            let mut marks = page.annotations.iter();
            let mark: &Annotation = marks.find(|mark| mark.id == id)?;
            page.placed(mark, rect).ok().map(|placed| placed.rect)
        }
    }
}

/// За что взялись в этой точке страницы. `scale` — точек экрана в пункте.
pub(crate) fn part(chosen: &Chosen, point: Point, scale: f32) -> Option<(i8, i8)> {
    let rect = &chosen.rect;
    if chosen.is_resizable {
        let far = HANDLE / scale;
        let near = |shift: f32, side: i8, length: f32| {
            // Внутри рамки маркер меньше: маленькую пометку иначе не за что
            // было бы сдвинуть.
            let is_outside = shift * f32::from(side) > 0.0;
            shift.abs()
                <= if is_outside {
                    far
                } else {
                    far.min(length / 4.0)
                }
        };
        let found = handles(rect).into_iter().find(|(place, side)| {
            near(point.x - place.x, side.0, rect.width)
                && near(point.y - place.y, side.1, rect.height)
        });
        if let Some((_, side)) = found {
            return Some(side);
        }
    }
    rect.contains(point).then_some((0, 0))
}

/// Внутри крупного скана при чтении растягивают область для копирования
/// или OCR. Для переноса остаётся полоса вдоль рамки и режим правки.
pub(crate) fn inside_scan(page: &ro_pdf::Page, rect: Rect, point: Point, scale: f32) -> bool {
    let edge = HANDLE / scale;
    rect.width * rect.height >= page.width * page.height / 2.0
        && point.x > rect.x + edge
        && point.y > rect.y + edge
        && point.x < rect.right() - edge
        && point.y < rect.bottom() - edge
}

pub(crate) fn cursor(side: (i8, i8)) -> CursorIcon {
    match side {
        (0, 0) => CursorIcon::Move,
        (0, _) => CursorIcon::ResizeVertical,
        (_, 0) => CursorIcon::ResizeHorizontal,
        (x, y) if x == y => CursorIcon::ResizeNwSe,
        _ => CursorIcon::ResizeNeSw,
    }
}

impl Grip {
    pub fn new(chosen: &Chosen, side: (i8, i8), start: Point) -> Self {
        Self {
            page: chosen.page,
            held: chosen.held,
            side,
            start,
            from: chosen.rect,
            now: None,
        }
    }

    /// Ведёт рамку за указателем. Недопустимый размер оставляет прежнюю.
    pub fn follow(&mut self, session: &PdfSession, point: Point, is_shift: bool) {
        let Some(chosen) = chosen(session).filter(|chosen| chosen.held == self.held) else {
            self.now = None;
            return;
        };
        let (dx, dy) = (point.x - self.start.x, point.y - self.start.y);
        let rect = match self.side {
            (0, 0) => Rect {
                x: self.from.x + dx,
                y: self.from.y + dy,
                ..self.from
            },
            // Изображение за угол сохраняет пропорции, как на слайде.
            side => {
                let keeps = is_shift != chosen.is_picture;
                resized(&self.from, side, (dx, dy), keeps)
            }
        };
        if let Some(rect) = placed(session, &chosen, rect) {
            self.now = Some(rect);
        }
    }

    /// Рамка, если её сдвинули.
    pub fn finish(self) -> Option<Placed> {
        let rect = self.now.filter(|now| *now != self.from)?;
        Some(Placed {
            rect,
            is_step: false,
        })
    }
}

/// Сдвиг стрелками: на пункт, с Shift — на десять.
pub(crate) fn step(ui: &Ui, chosen: &Chosen) -> Option<Placed> {
    let (x, y) = ui.input(|input| {
        let presses = |key: Key| input.num_presses(key) as f32;
        let length = if input.modifiers.shift { 10.0 } else { 1.0 };
        let axis = |more: Key, less: Key| (presses(more) - presses(less)) * length;
        (
            axis(Key::ArrowRight, Key::ArrowLeft),
            axis(Key::ArrowDown, Key::ArrowUp),
        )
    });
    let rect = Rect {
        x: chosen.rect.x + x,
        y: chosen.rect.y + y,
        ..chosen.rect
    };
    (x != 0.0 || y != 0.0).then_some(Placed {
        rect,
        is_step: true,
    })
}

/// Маркеры вокруг рамки на экране.
pub(crate) fn paint(painter: &Painter, rect: egui::Rect, color: Color32) {
    let (left, top) = (rect.left(), rect.top());
    let own = Rect::new(left, top, rect.width(), rect.height());
    for (place, _) in handles(&own) {
        let middle: Pos2 = pos2(place.x, place.y);
        let square = egui::Rect::from_center_size(middle, Vec2::splat(HANDLE));
        painter.rect_filled(square, 1.0, Color32::WHITE);
        painter.rect_stroke(square, 1.0, Stroke::new(1.5, color), StrokeKind::Inside);
    }
}

/// Середины маркеров: сначала углы, затем стороны.
fn handles(rect: &Rect) -> [(Point, (i8, i8)); 8] {
    let sides = [
        (-1, -1),
        (1, -1),
        (1, 1),
        (-1, 1),
        (0, -1),
        (1, 0),
        (0, 1),
        (-1, 0),
    ];
    let along = |at: f32, length: f32, side: i8| at + length * (f32::from(side) + 1.0) / 2.0;
    sides.map(|side| {
        let place = Point {
            x: along(rect.x, rect.width, side.0),
            y: along(rect.y, rect.height, side.1),
        };
        (place, side)
    })
}

/// Рамка после сдвига края. Противоположный край остаётся на месте.
fn resized(from: &Rect, side: (i8, i8), delta: (f32, f32), keeps: bool) -> Rect {
    let length = |length: f32, side: i8, delta: f32| match side {
        0 => length,
        side => (length + delta * f32::from(side)).max(MIN.min(length)),
    };
    let mut width = length(from.width, side.0, delta.0);
    let mut height = length(from.height, side.1, delta.1);
    if keeps && side.0 != 0 && side.1 != 0 && from.width > 0.0 && from.height > 0.0 {
        let share = ro_view_kit::corner_scale(
            (from.width.into(), from.height.into()),
            (
                f64::from(delta.0) * f64::from(side.0),
                f64::from(delta.1) * f64::from(side.1),
            ),
            MIN.into(),
        ) as f32;
        (width, height) = (from.width * share, from.height * share);
    }
    let start = |at: f32, old: f32, new: f32, side: i8| match side {
        -1 => at + old - new,
        _ => at,
    };
    Rect::new(
        start(from.x, from.width, width, side.0),
        start(from.y, from.height, height, side.1),
        width,
        height,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_opposite_corner_stays() {
        let from = Rect::new(10.0, 20.0, 40.0, 20.0);
        let kept = resized(&from, (-1, -1), (-40.0, 0.0), true);
        assert_eq!(kept, Rect::new(-30.0, 0.0, 80.0, 40.0));
        let free = resized(&from, (1, 0), (-100.0, 5.0), true);
        assert_eq!(free, Rect::new(10.0, 20.0, MIN, 20.0));
    }
}
