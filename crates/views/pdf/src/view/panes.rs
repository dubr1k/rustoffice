//! Дополнительный вид для сверки и лупа поверх текущего листа.
use super::{Kit, PdfSession, PdfShown, PdfSource, PdfView, Place, Sheet};
use egui::{Pos2, Rect, StrokeKind, Ui, UiBuilder, vec2};
use ro_view_kit::{Icon, icon_button};

#[derive(Default)]
pub(super) struct Companion {
    page: usize,
    view: PdfView,
}

impl PdfView {
    pub fn is_split(&self) -> bool {
        self.companion.is_some()
    }
    pub fn toggle_split(&mut self) {
        self.resize_panel();
        self.companion = if self.is_split() {
            None
        } else {
            Some(Box::new(Companion {
                page: self.current,
                ..Default::default()
            }))
        }
    }

    pub(super) fn show_split(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &mut PdfSession,
        zoom: f32,
        source: &PdfSource,
    ) -> PdfShown {
        let full = ui.available_rect_before_wrap();
        let mut left = full;
        let mut right = full;
        if full.width() >= full.height() {
            left.max.x = full.center().x - 2.;
            right.min.x = full.center().x + 2.;
        } else {
            left.max.y = full.center().y - 2.;
            right.min.y = full.center().y + 2.;
        }
        if let Some(other) = &mut self.companion {
            let last = session.model().pages.len().saturating_sub(1);
            other.page = other.page.min(last);
            let mut preview = ui.new_child(UiBuilder::new().id_salt("comparison").max_rect(left));
            preview.set_clip_rect(left.intersect(ui.clip_rect()));
            let l = kit.language;
            preview.horizontal_wrapped(|ui| {
                if icon_button(
                    ui,
                    Icon::ArrowLeft,
                    l.pick("Предыдущая страница для сверки", "Previous reference page"),
                    other.page > 0,
                )
                .clicked()
                {
                    other.page = other.page.saturating_sub(1);
                }
                ui.label(format!("{} / {}", other.page + 1, last + 1));
                if icon_button(
                    ui,
                    Icon::Arrow,
                    l.pick("Следующая страница для сверки", "Next reference page"),
                    other.page < last,
                )
                .clicked()
                {
                    other.page = (other.page + 1).min(last);
                }
                if icon_button(
                    ui,
                    Icon::Link,
                    l.pick(
                        "Показать текущую страницу для сверки",
                        "Use current page for comparison",
                    ),
                    true,
                )
                .clicked()
                {
                    other.page = self.current.min(last);
                }
            });
            other.view.night_mode = self.night_mode;
            let response = other.view.show_fitted(
                &mut preview,
                kit,
                session,
                source,
                other.page..other.page + 1,
            );
            let (delta, now) = preview.input(|i| (i.smooth_scroll_delta().y, i.time));
            if response.hovered()
                && delta != 0.
                && preview.input(|i| i.time)
                    >= preview.data(|d| d.get_temp::<f64>(response.id).unwrap_or_default())
            {
                other.page = if delta < 0. {
                    (other.page + 1).min(last)
                } else {
                    other.page.saturating_sub(1)
                };
                preview.data_mut(|d| d.insert_temp(response.id, now + 0.25));
                preview.ctx().request_repaint();
            }
        }
        let mut editor = ui.new_child(UiBuilder::new().max_rect(right));
        editor.set_clip_rect(ui.clip_rect().intersect(right));
        self.show_editor(&mut editor, kit, session, zoom)
    }

    pub(super) fn lens(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        place: Place,
        at: Pos2,
    ) {
        let Some((page, point)) = self.locate(session.model(), place, at, None) else {
            return;
        };
        let sheet = &session.model().pages[page];
        if !sheet.bounds().contains(point) {
            return;
        }
        let clip = ui.clip_rect();
        let size = clip.size().min(vec2(238., 158.));
        if size.min_elem() < 32. {
            return;
        }
        let center = at.clamp(clip.min + size * 0.5, clip.max - size * 0.5);
        let lens = Rect::from_center_size(center, size);
        let scale = place.scale_for(sheet) * 2.5;
        let area = Rect::from_min_size(
            center - vec2(point.x, point.y) * scale,
            vec2(sheet.width, sheet.height) * scale,
        );
        let mut inner = ui.new_child(UiBuilder::new().max_rect(lens));
        inner.set_clip_rect(lens);
        inner.painter().rect_filled(lens, 0., kit.colors.canvas);
        self.page(&inner, kit, session, Sheet { area, scale }, page, true);
        ui.painter()
            .rect_stroke(lens, 3., (2., kit.colors.focus), StrokeKind::Inside);
    }
}
