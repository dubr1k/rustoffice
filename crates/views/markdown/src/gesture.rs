//! Дробный масштаб без отдельной записи в атласе глифов для каждого шага.
//! На время движения верстаем ближайший меньший кегль и рисуем с точным
//! коэффициентом относительно указателя. Пауза или ввод возвращает точный кегль.
use egui::{Event, Ui, Vec2, emath::TSTransform};
use std::time::Duration;

#[derive(Default)]
pub(crate) struct Gesture {
    until: f64,
    target: f32,
    focus: Option<Vec2>,
    moving: bool,
}

impl Gesture {
    pub fn frame(&mut self, ui: &Ui, target: f32) -> Frame {
        let focus = ro_view_kit::zoom_focus(ui, ui.max_rect());
        let (now, free) = ui.input(|input| {
            let free = !input.pointer.any_down()
                && input.events.iter().all(|e| {
                    matches!(
                        e,
                        Event::Zoom(_) | Event::PointerMoved(_) | Event::ModifiersChanged(_)
                    )
                });
            (input.time, free)
        });
        if free && focus.is_some() {
            self.moving = now < self.until;
            self.target = target;
            self.focus = focus;
            self.until = now + 0.08;
        } else if !free || self.target != target || now >= self.until {
            let anchor = self
                .focus
                .take()
                .filter(|_| self.moving && target == self.target);
            *self = Self::default();
            return Frame {
                zoom: target,
                focus: focus.or(anchor),
                map: TSTransform::IDENTITY,
            };
        }
        let mut frame = Frame {
            zoom: target,
            focus: self.focus,
            map: TSTransform::IDENTITY,
        };
        if self.moving
            && let Some(offset) = self.focus
        {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(self.until - now));
            // Шаг 1/32 у обычного кегля. На мелком тексте уменьшаем шаг,
            // чтобы экранная поправка нигде не превышала 6,25 %.
            let steps = if target >= 0.5 {
                32.
            } else if target >= 0.25 {
                64.
            } else {
                256.
            };
            frame.zoom = (target * steps).floor().max(1.) / steps;
            let factor = target / frame.zoom;
            let anchor = ui.max_rect().min + offset;
            frame.map = TSTransform::new(anchor.to_vec2() * (1. - factor), factor);
        }
        frame
    }
}

pub(crate) struct Frame {
    pub zoom: f32,
    pub focus: Option<Vec2>,
    map: TSTransform,
}

impl Frame {
    /// Геометрию ввода и идентификаторы областей не меняем. У каждой
    /// половины разделённого окна своя точка и своя рамка отсечения.
    pub fn paint<T>(&self, ui: &mut Ui, child: &mut Ui, draw: impl FnOnce(&mut Ui) -> T) -> T {
        if self.map == TSTransform::IDENTITY {
            return draw(child);
        }
        child.set_clip_rect(self.map.inverse() * child.clip_rect().intersect(child.max_rect()));
        let ime = ui.ctx().output(|o| o.ime);
        let result = ui.with_visual_transform(self.map, |_| draw(child)).inner;
        ui.ctx().output_mut(|output| {
            if let Some(current) = &mut output.ime
                && Some(*current) != ime
            {
                current.cursor_rect = self.map * current.cursor_rect;
            }
        });
        result
    }
}
