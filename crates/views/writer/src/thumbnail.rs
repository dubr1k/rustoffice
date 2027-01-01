//! Миниатюры используют уже готовую вёрстку вкладки, включая разрывы абзацев.
use crate::WriterView;
use egui::{Rect, Ui, Vec2, emath::TSTransform, vec2};
use ro_view_kit::{Kit, SCREEN_PER_POINT};
use ro_writer::{Position, WriterSession};

impl WriterView {
    pub fn prepare_thumbnails(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &WriterSession,
        zoom: f32,
    ) -> usize {
        let zoom = self.fitted_zoom().unwrap_or(zoom);
        if !self.keep_layout(ui, kit, session) {
            self.update(ui.ctx(), kit, session, zoom * SCREEN_PER_POINT);
        }
        self.spot(session.model(), session.selection().head)
            .map_or(0, |spot| spot.page)
    }

    pub fn page_size(&self, page: usize) -> Option<Vec2> {
        let sheet = self.layout.pages.get(page)?.sheet;
        Some(vec2(sheet.width, sheet.height))
    }

    pub fn page_start(&mut self, session: &WriterSession, page: usize) -> Option<Position> {
        let pos = self.nearest(session.model(), page, Vec2::ZERO)?;
        self.seen = None;
        Some(pos)
    }

    pub fn thumbnail<'a>(
        &mut self,
        ui: &mut Ui,
        kit: &mut Kit,
        session: &WriterSession,
        page: usize,
        area: Rect,
        resource: &dyn Fn(&str) -> Option<&'a [u8]>,
    ) {
        let Some(size) = self.page_size(page) else {
            return;
        };
        let paper = Rect::from_min_size(egui::Pos2::ZERO, size);
        let transform = TSTransform::new(area.min.to_vec2(), area.width() / size.x);
        let clip = transform.inverse() * area.intersect(ui.clip_rect());
        let marks = self.objects.marks.len();
        let formatting = std::mem::take(&mut self.formatting_marks);
        let scale = self.layout_scale();
        ui.with_visual_transform(transform, |ui| {
            ui.set_clip_rect(clip);
            self.draw_plain_page(ui, kit, session.model(), (page, paper), scale, resource);
        });
        self.formatting_marks = formatting;
        self.objects.marks.truncate(marks);
    }
}
