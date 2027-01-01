//! При непрерывном масштабировании большой книги используем уже разбитые
//! строки. Новая вёрстка нужна после паузы и до обработки любого ввода.
use std::time::Duration;

use super::fit::Pin;
use super::{Stamp, WriterSession, WriterView};
use crate::paper::RULER_HEIGHT;
use egui::{Event, Ui, Vec2, emath::TSTransform, vec2};
use ro_view_kit::Kit;

const QUIET: f64 = 0.080;

pub(super) struct Gesture {
    pin: Pin,
    scale: f32,
    until: f64,
}

impl WriterView {
    // Миниатюры могут быть вызваны до полотна. В этот момент важно сохранить
    // прежние размеры страниц, по которым будет вычислена точка под пальцами.
    pub(crate) fn keep_layout(&self, ui: &Ui, kit: &Kit, session: &WriterSession) -> bool {
        self.pages() >= 8
            && self.fits_width().is_none()
            && self.stamp == Some(Stamp::new(ui.ctx(), kit, session, self.layout_scale()))
            && (self.gesture.is_some() || ui.input(|i| i.zoom_delta() != 1.))
    }

    pub(super) fn gesture_pin(
        &mut self,
        ui: &Ui,
        kit: &Kit,
        session: &WriterSession,
        scale: f32,
    ) -> Option<Pin> {
        let pin = self.zoom_pin(ui);
        let same = self.keep_layout(ui, kit, session);
        let previous = self.gesture.take();
        if self.fits_width().is_some() {
            return None;
        }
        let fallback = previous
            .as_ref()
            .filter(|g| g.scale == scale)
            .map(|g| g.pin);
        if !same {
            return pin.or(fallback);
        }
        let (now, free) = ui.input(|i| {
            let free = !i.pointer.any_down()
                && i.events.iter().all(|e| match e {
                    Event::PointerMoved(_) | Event::Zoom(_) | Event::ModifiersChanged(_) => true,
                    Event::MouseWheel {
                        delta, modifiers, ..
                    } => *delta == Vec2::ZERO || modifiers.command || modifiers.ctrl,
                    _ => false,
                });
            (i.time, free)
        });
        if free && self.preedit.is_empty() && !self.objects.editing() {
            self.gesture = if let Some(pin) = pin {
                Some(Gesture {
                    pin,
                    scale,
                    until: now + QUIET,
                })
            } else {
                previous.filter(|g| now < g.until && g.scale == scale)
            };
            if let Some(g) = &self.gesture {
                ui.ctx()
                    .request_repaint_after(Duration::from_secs_f64(g.until - now));
                return Some(g.pin);
            }
        }
        pin.or(fallback)
    }

    /// Преобразование в координатах полотна. Высота линейки остаётся
    /// постоянной, первая страница при увеличении не съезжает вниз.
    pub(super) fn projection(&self) -> TSTransform {
        let k = self
            .gesture
            .as_ref()
            .map_or(1., |g| g.scale / self.layout_scale());
        TSTransform::new(vec2(0., RULER_HEIGHT * (1. - k)), k)
    }

    pub(super) fn display_canvas(&self, size: Vec2) -> Vec2 {
        let map = self.projection();
        let base = self.canvas(size / map.scaling);
        ((map * base.to_pos2()).to_vec2()).max(size)
    }
}
