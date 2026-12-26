//! Выделение прямоугольника. В долгом кадре отпускание кнопки уже сбросило
//! press_origin и dragged_by, а последующее движение могло увести указатель.

use egui::{Event, PointerButton, Response, Ui, Vec2, vec2};
use ro_pdf::{Part, PdfSession, Rect, Selection};

use super::{Held, PdfView, Place, grip};

impl PdfView {
    pub(super) fn drag_region(
        &mut self,
        ui: &Ui,
        session: &PdfSession,
        response: &Response,
        place: Place,
    ) -> Option<Selection> {
        let previous = self.corner.take();
        if self.content.is_on || self.blank_tool.is_some() || !response.enabled() {
            return None;
        }
        let (press, release, down) = ui.input(|input| {
            let mut press = None;
            let mut release = None;
            for event in &input.events {
                if let Event::PointerButton {
                    pos,
                    button: PointerButton::Primary,
                    pressed,
                    ..
                } = event
                {
                    if *pressed {
                        press = Some(*pos);
                        release = None;
                    } else {
                        release = Some(*pos);
                    }
                }
            }
            (press, release, input.pointer.primary_down())
        });
        let model = session.model();
        let (page, corner) = if let Some(start) = press {
            if !response.interact_rect.contains(start)
                || ui.ctx().layer_id_at(start) != Some(ui.layer_id())
                || (down && !response.is_pointer_button_down_on())
            {
                return None;
            }
            let (page, point) = self.locate(model, place, start, None)?;
            let sheet = &model.pages[page];
            if !sheet.bounds().contains(point)
                || sheet
                    .widgets
                    .iter()
                    .any(|w| w.is_shown && w.rect.contains(point))
            {
                return None;
            }
            // За один кадр carry мог не увидеть захват маркера или рисунка.
            // Середина крупного скана по-прежнему доступна для выделения.
            if release.is_some()
                && self.review.is_none()
                && let Some(chosen) = grip::chosen(session).filter(|c| c.page == page)
                && let Some(side) = grip::part(&chosen, point, place.scale_for(sheet))
                && !(side == (0, 0)
                    && matches!(chosen.held, Held::Part(Part::Image(_)))
                    && grip::inside_scan(sheet, chosen.rect, point, place.scale_for(sheet)))
            {
                return None;
            }
            (page, point)
        } else {
            previous?
        };
        // Пока удерживали кнопку мыши, лист могли удалить.
        let sheet = model.pages.get(page)?;
        let area = self.area(model, place, page);
        let position = if down {
            self.corner = Some((page, corner));
            if !response.dragged_by(PointerButton::Primary) {
                return None;
            }
            let end = response.interact_pointer_pos()?;
            ui.scroll_to_rect(egui::Rect::from_center_size(end, Vec2::splat(4.0)), None);
            end
        } else {
            let end = release?;
            let start = area.min + vec2(corner.x, corner.y) * place.scale_for(sheet);
            let tolerance = ui.ctx().options(|o| o.input_options.max_click_dist);
            if !response.drag_stopped_by(PointerButton::Primary) && start.distance(end) <= tolerance
            {
                return None;
            }
            end
        };
        let (_, opposite) = self.locate(model, place, position, Some(page))?;
        let region = model
            .region(page, Rect::from_corners(corner, opposite))
            .ok();
        response.request_focus();
        Some(Selection {
            page,
            region,
            ..Selection::default()
        })
    }
}
