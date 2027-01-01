//! Подгонка листа в пределах рабочей области после размещения панелей.

use super::{SCREEN_PER_POINT, WriterSession, WriterView};
use crate::paper::{GAP, Paper, RULER_HEIGHT};
use egui::{Rect, ScrollArea, Ui, Vec2, vec2};

#[derive(Default, Clone, Copy)]
pub(crate) struct Fit {
    width_only: Option<bool>,
    zoom: Option<f32>,
    align: bool,
    page: usize,
    fraction: f32,
    viewport: Option<Rect>,
}

#[derive(Clone, Copy)]
pub(super) struct Pin {
    page: usize,
    local: Vec2,
    screen: Vec2,
}

impl WriterView {
    /// Берём адрес на старом листе до пересчёта вёрстки.
    pub(super) fn zoom_pin(&self, ui: &Ui) -> Option<Pin> {
        let viewport = self.fit.viewport?;
        let screen = ro_view_kit::zoom_focus(ui, ui.available_rect_before_wrap())?;
        let factor = self.projection().scaling;
        let at = viewport.min.to_vec2() + screen / factor;
        let page = self.layout.page_at(at.y);
        let sheet = self.layout.pages.get(page)?.sheet;
        let corner = self.page_corner(page, self.canvas(viewport.size()));
        // В линейке и зазорах фиксируем край листа, а не точку за ним.
        let local = (at - corner).clamp(Vec2::ZERO, vec2(sheet.width, sheet.height));
        Some(Pin {
            page,
            local: local / self.layout_scale(),
            screen: (corner + local - viewport.min.to_vec2()) * factor,
        })
    }

    /// Номер листа с кареткой с единицы, как на панели миниатюр.
    pub fn current_page(&self, session: &WriterSession) -> usize {
        self.spot(session.model(), session.selection().head)
            .map_or(self.fit.page, |spot| spot.page)
            + 1
    }

    /// Подогнать текущий лист по ширине или целиком.
    pub fn fit_page(&mut self, width_only: bool) {
        self.fit.width_only = Some(width_only);
        self.fit.align = true;
    }

    /// Some(true) — по ширине, Some(false) — целиком, None — ручной масштаб.
    pub fn fits_width(&self) -> Option<bool> {
        self.fit.width_only
    }

    pub fn fitted_zoom(&self) -> Option<f32> {
        self.fit.zoom
    }

    pub fn clear_fit(&mut self) {
        if self.fit.width_only.take().is_some() {
            self.fit.zoom = None;
            self.fit.align = true;
        }
    }

    pub(super) fn page_zoom(&mut self, ui: &Ui, session: &WriterSession, manual: f32) -> f32 {
        let Some(width_only) = self.fits_width() else {
            return manual;
        };
        let size = ui.available_size();
        let sheet = if let Some(page) = self.page_size(self.fit.page) {
            page * (SCREEN_PER_POINT / self.layout_scale())
        } else {
            let section = session
                .model()
                .section_at(session.selection().head.paragraph);
            let sheet = Paper::new(section, SCREEN_PER_POINT).sheet;
            vec2(sheet.width, sheet.height)
        };
        let width = (size.x - 2.0 * GAP) / sheet.x;
        let height = (size.y - RULER_HEIGHT - GAP) / sheet.y;
        let zoom = if width_only { width } else { width.min(height) }.clamp(0.1, 4.0);
        // Пересчёт по размеру предыдущей вёрстки может отличаться в последнем разряде.
        if let Some(old) = self.fit.zoom.filter(|old| (*old - zoom).abs() < 0.00001) {
            return old;
        }
        self.fit.zoom = Some(zoom);
        self.fit.align = true;
        ui.ctx().request_repaint();
        zoom
    }

    pub(super) fn align_page(
        &mut self,
        area: ScrollArea,
        size: Vec2,
        pin: Option<Pin>,
    ) -> ScrollArea {
        if let Some(pin) = pin.filter(|p| p.page < self.layout.pages.len()) {
            self.fit.align = false;
            let map = self.projection();
            let canvas = self.display_canvas(size);
            let corner = self.page_corner(pin.page, canvas / map.scaling);
            let at = corner + pin.local * self.layout_scale();
            let offset = (map * at.to_pos2()).to_vec2() - pin.screen;
            return area.scroll_offset(offset.clamp(Vec2::ZERO, canvas - size));
        }
        if !std::mem::take(&mut self.fit.align) {
            return area;
        }
        let Some(paper) = self.layout.pages.get(self.fit.page) else {
            return area;
        };
        let x = (self.canvas(size).x - size.x) * 0.5;
        let y = if self.fits_width() == Some(false) {
            paper.top - RULER_HEIGHT
        } else {
            paper.top + paper.sheet.height * self.fit.fraction - size.y * 0.5
        };
        area.scroll_offset(vec2(x, y.max(0.0)))
    }

    // При прокрутке каретка может остаться на другом листе.
    pub(super) fn track_page(&mut self, viewport: Rect) {
        self.fit.viewport = Some(viewport);
        let center = viewport.center().y;
        self.fit.page = self.layout.page_at(center);
        if let Some(paper) = self.layout.pages.get(self.fit.page) {
            self.fit.fraction = ((center - paper.top) / paper.sheet.height).clamp(0., 1.);
        }
    }
}
