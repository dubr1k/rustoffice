//! Чтение в окне с ручным перелистыванием и эффектами текущего слайда.

use super::{Kit, Presentation, Rect, SlideShow, Ui, tr};
use ro_view_kit::{Icon, icon_button, illustrated};

impl SlideShow {
    /// Использует тот же показ с переходами и ссылками, но без автосмены.
    pub fn reading(mut self) -> Self {
        self.reading = true;
        self.uses_timings = false;
        self
    }

    pub fn is_reading(&self) -> bool {
        self.reading
    }

    pub(super) fn reading_bar(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        model: &Presentation,
        area: Rect,
        now: f64,
    ) -> bool {
        let l = kit.language;
        let mut bar =
            ui.new_child(egui::UiBuilder::new().max_rect(area.shrink2(egui::vec2(8., 4.))));
        ui.painter().rect_filled(area, 0., kit.colors.bar);
        let mut exit = false;
        bar.horizontal(|ui| {
            let enabled = self.asked.is_none();
            let previous = l.pick("Назад по показу", "Previous step");
            let next = l.pick("Вперёд по показу", "Next step");
            if icon_button(ui, Icon::ArrowLeft, previous, enabled).clicked() {
                self.typed.clear();
                self.backward(model, now);
            }
            if icon_button(ui, Icon::Arrow, next, enabled).clicked() {
                self.typed.clear();
                exit = !self.forward(model, now);
            }
            let (number, count) = (self.index() + 1, model.slides.len());
            ui.label(tr!(
                l,
                "Слайд {number} из {count}",
                "Slide {number} of {count}"
            ));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let close = l.pick("Завершить чтение", "End reading");
                exit |= if ui.available_width() < 195. {
                    icon_button(ui, Icon::Close, close, true).clicked()
                } else {
                    ui.add(illustrated(Icon::Close, close))
                        .on_hover_text("Esc")
                        .clicked()
                };
            });
        });
        exit
    }
}
