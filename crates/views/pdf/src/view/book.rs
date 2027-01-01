//! Показ целых страниц одного или разного размера в общем масштабе.
//! Состояние обычной прокрутки остаётся у редактора.

use super::{Job, PdfSession, PdfSource, PdfView, Raster, Sheet};
use egui::{Color32, Rect, Response, Sense, Ui, pos2, vec2};
use ro_view_kit::Kit;
use std::ops::Range;

impl PdfView {
    /// Отдельный режим чтения. Показывает видимые пометки и текущие правки,
    /// не принимает ввода в поля и не попадает в историю изменений.
    pub fn show_fitted(
        &mut self,
        ui: &mut Ui,
        kit: &Kit,
        session: &PdfSession,
        source: &PdfSource,
        range: Range<usize>,
    ) -> Response {
        self.update(ui, session, source);
        let (screen, response) = ui.allocate_exact_size(ui.available_size(), Sense::click());
        ui.painter().rect_filled(screen, 0., Color32::from_gray(20));
        let Some(pages) = session.model().pages.get(range.clone()) else {
            return response;
        };
        let gap = if pages.len() > 1 { 8. } else { 0. };
        let width: f32 = pages.iter().map(|p| p.width).sum();
        let height = pages.iter().map(|p| p.height).fold(0., f32::max);
        let scale = ((screen.width() - gap) / width).min(screen.height() / height);
        if !scale.is_finite() || scale <= 0. || pages.is_empty() || pages.len() > 2 {
            return response;
        }
        let max_side = ui.input(|input| input.max_texture_side.min(8192)) as f32;
        let dense = scale * ui.ctx().pixels_per_point();
        let mut jobs = Vec::new();
        // Вернём подходящую текстуру из кэша до рисования разворота.
        for sheet in pages {
            if let Some(key) = self.raster.as_mut().and_then(|r| r.key(sheet)) {
                jobs.push(Job {
                    page: key,
                    scale: Raster::page_scale(sheet.width, sheet.height, dense, max_side),
                    region: None,
                });
            }
        }
        if let Some(raster) = &mut self.raster {
            raster.request(jobs);
        }
        let mut x = screen.center().x - (width * scale + gap) * 0.5;
        for (page, sheet) in range.zip(pages) {
            let size = vec2(sheet.width, sheet.height) * scale;
            let y = screen.center().y - size.y * 0.5;
            let area = Rect::from_min_size(pos2(x.round(), y.round()), size);
            self.page(ui, kit, session, Sheet { area, scale }, page, true);
            x += size.x + gap;
        }
        response
    }
}
