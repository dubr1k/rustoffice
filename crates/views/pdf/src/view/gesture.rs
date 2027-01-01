//! Для одиночной смены масштаба сразу нужна точная плотность. Серия
//! событий может прийти с пустыми кадрами между ними, пока рисуется лист.
use egui::Ui;
use std::time::Duration;

#[derive(Default)]
pub(super) struct Pinch {
    until: f64,
    scale: f32,
    moving: bool,
}

impl Pinch {
    pub(super) fn active(&mut self, ui: &Ui, scale: f32) -> bool {
        let (now, zoom) = ui.input(|input| (input.time, input.zoom_delta() != 1.));
        if zoom {
            self.moving = now < self.until;
            self.until = now + 0.080;
            self.scale = scale;
        } else if now >= self.until || scale != self.scale {
            *self = Self::default();
        }
        if self.moving {
            ui.ctx()
                .request_repaint_after(Duration::from_secs_f64(self.until - now));
        }
        self.moving
    }
}
