//! Изображение для навигации. Поворот и происхождение страницы учитывает Raster.
use super::{PdfView, Sheet, marks};
use egui::{Color32, Rect, Ui, pos2};
use ro_pdf::{Body, Page};

impl PdfView {
    pub fn thumbnail(&mut self, ui: &Ui, page: &Page, area: Rect) {
        let dark = self.reads_at_night();
        let Some(raster) = &mut self.raster else {
            ui.ctx().request_repaint();
            return;
        };
        let painter = ui.painter().with_clip_rect(area.intersect(ui.clip_rect()));
        raster.night = dark;
        if dark {
            painter.rect_filled(area, 0., crate::night::PAPER);
        }
        match raster.thumbnail(page) {
            Ok(Some(texture)) => {
                painter.image(
                    texture,
                    area,
                    Rect::from_min_max(pos2(0., 0.), pos2(1., 1.)),
                    Color32::WHITE,
                );
            }
            Err(_) => {
                painter.text(
                    area.center(),
                    egui::Align2::CENTER_CENTER,
                    "!",
                    egui::FontId::proportional(16.),
                    Color32::DARK_RED,
                );
            }
            Ok(None) => {}
        }
        let sheet = Sheet {
            area,
            scale: area.width() / page.width.max(0.01),
        };
        for mark in &page.annotations {
            match &mark.body {
                Body::Picture(picture) => {
                    self.stamps.paint(&painter, sheet.rect(&mark.rect), picture)
                }
                _ => marks::paint(&painter, mark, sheet, dark),
            }
        }
    }
}
