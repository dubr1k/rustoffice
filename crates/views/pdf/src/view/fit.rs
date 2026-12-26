//! В режиме «Страница целиком» на каждый лист отведена высота окна.
//! Поэтому разные форматы листов можно листать без смены системы прокрутки.

use super::{GAP, Page, PdfSession, PdfView, Place, SCREEN_PER_POINT};
use egui::{ScrollArea, Ui, Vec2, vec2};

#[derive(Default)]
pub(super) struct Fit {
    zoom: Option<f32>,
    viewport: Option<Vec2>,
}

impl Place {
    /// Общий расчёт для рисунка страницы и координат инструментов.
    pub(super) fn scale_for(self, page: &Page) -> f32 {
        let Some(height) = self.fit_height else {
            return self.scale;
        };
        let available = (vec2(self.width, height) - Vec2::splat(2. * GAP)).max(Vec2::splat(1.));
        (available / vec2(page.width, page.height)).min_elem()
    }
}

impl PdfView {
    /// При выключении возвращается ручной масштаб вкладки.
    pub fn toggle_fit_page(&mut self) {
        self.fit.zoom = self.fit.zoom.is_none().then_some(1.);
    }

    /// Фактический масштаб текущей страницы, пока включена подгонка.
    pub fn fitted_zoom(&self) -> Option<f32> {
        self.fit.zoom
    }

    pub(super) fn update_zoom(&mut self, ui: &Ui, session: &PdfSession, place: Place) {
        if let Some(zoom) = &mut self.fit.zoom
            && let Some(page) = session.model().pages.get(self.current)
        {
            let next = place.scale_for(page) / SCREEN_PER_POINT;
            if *zoom != next {
                *zoom = next;
                ui.ctx().request_repaint();
            }
        }
    }

    /// Переносим текущую страницу между раскладками до определения видимых
    /// страниц. В остальных кадрах оставляем прокрутку пользователю.
    pub(super) fn scroll_area(
        &mut self,
        session: &PdfSession,
        viewport: Vec2,
        scale: f32,
        width: f32,
    ) -> ScrollArea {
        let pages = &session.model().pages;
        let current = self.current.min(pages.len().saturating_sub(1));
        if self.fit.zoom.is_none() {
            let area = ScrollArea::both();
            if self.fit.viewport.take().is_some() && !pages.is_empty() {
                let top = self.tops[current] * scale + GAP * current as f32;
                let spare = (viewport.y - pages[current].height * scale - 2. * GAP).max(0.);
                let x = (width - viewport.x).max(0.) * 0.5;
                return area.scroll_offset(vec2(x, (top - spare * 0.5).max(0.)));
            }
            return area;
        }
        let area = ScrollArea::vertical();
        let resized = self.fit.viewport.replace(viewport) != Some(viewport);
        let selection = *session.selection();
        let target = if let Some((page, _)) = self.travel.aim.take() {
            page
        } else if self.seen != Some(selection) && self.pen.is_none() {
            selection.page
        } else if resized {
            current
        } else {
            return area;
        };
        self.seen = Some(selection);
        let index = target.min(pages.len().saturating_sub(1));
        area.scroll_offset(vec2(0., index as f32 * viewport.y))
    }
}
