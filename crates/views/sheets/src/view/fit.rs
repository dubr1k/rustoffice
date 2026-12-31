//! Масштаб для текущего диапазона с учётом разбивки на закреплённые области.

use super::{Kit, Lane, SCREEN_PER_POINT, Selection, SheetsSession, SheetsView};
use egui::{Rect, Ui, Vec2};

#[derive(Default)]
pub(super) struct Fit {
    requested: bool,
    restore: bool,
    zoom: Option<f32>,
    target: Option<(Selection, Vec2)>,
}

impl SheetsView {
    /// Расчёт при отрисовке, когда известен размер сетки без панелей.
    pub fn fit_selection(&mut self) {
        self.fit.requested = true;
    }

    pub fn fitted_zoom(&self) -> Option<f32> {
        self.fit.zoom
    }

    pub fn clear_fit(&mut self) {
        self.fit = Fit {
            restore: self.fit.zoom.is_some() || self.fit.restore,
            ..Fit::default()
        };
    }

    pub(super) fn grid_scale(
        &mut self,
        ui: &Ui,
        kit: &mut Kit,
        session: &SheetsSession,
        cells: Rect,
        manual: f32,
    ) -> f32 {
        let selection = *session.selection();
        let mut zoom = self.fitted_zoom().unwrap_or(manual);
        let pin = ro_view_kit::zoom_focus(ui, cells)
            .filter(|_| self.seen_sheet() == Some(selection.sheet))
            .map(|screen| {
                let x = f64::from(screen.x);
                let y = f64::from(screen.y);
                (x, y, self.columns.zoom_pin(x), self.rows.zoom_pin(y))
            });
        self.update(ui, kit, session, cells, zoom * SCREEN_PER_POINT);
        let restore = std::mem::take(&mut self.fit.restore);
        if let Some((x, y, column, row)) = pin {
            self.columns.restore_pin(x, column);
            self.rows.restore_pin(y, row);
        } else if restore {
            self.reveal_cell(selection.active);
        }
        // Пересчитываем при изменении окна. Выбор другой ячейки не должен
        // неожиданно увеличивать её на всё окно.
        let resized = self
            .fit
            .target
            .is_some_and(|(target, size)| target == selection && size != cells.size());
        if !self.fit.requested && !resized {
            return zoom * SCREEN_PER_POINT;
        }
        let range = self.source(&selection, session.model());
        // Размер каждой ячейки округляется отдельно. Уточняем результат,
        // только если после округления край выделения вышел за пределы окна.
        for pass in 0..3 {
            let across = ratio(&self.columns, range.start.column, range.end.column);
            let down = ratio(&self.rows, range.start.row, range.end.row);
            let factor = across.min(down) as f32;
            if pass > 0 && factor >= 1.0 {
                break;
            }
            // Ряды одинаковой высоты могут второй раз округлиться
            // до тех же пикселей. Оставляем запас ещё в один пиксель
            // на строку или столбец только по переполненной оси.
            let factor = if pass == 2 {
                let safety = |value: f64, count: u32, length: f64| {
                    if value >= 1. {
                        value
                    } else {
                        value * (1. - f64::from(count) / length.max(1.)).max(0.8)
                    }
                };
                safety(
                    across,
                    range.end.column - range.start.column + 1,
                    self.columns.view,
                )
                .min(safety(
                    down,
                    range.end.row - range.start.row + 1,
                    self.rows.view,
                )) as f32
            } else {
                factor
            };
            let next = (zoom * factor).clamp(0.25, 4.0);
            if next == zoom {
                break;
            }
            zoom = next;
            self.update(ui, kit, session, cells, zoom * SCREEN_PER_POINT);
        }
        align(&mut self.columns, range.start.column);
        align(&mut self.rows, range.start.row);
        self.reveal_cell(selection.active);
        self.seen = Some(selection);
        self.fit = Fit {
            zoom: Some(zoom),
            target: Some((selection, cells.size())),
            ..Fit::default()
        };
        ui.ctx().request_repaint();
        zoom * SCREEN_PER_POINT
    }
}

fn ratio(lane: &Lane, start: u32, end: u32) -> f64 {
    let edge = lane.axis.start(end) + lane.axis.size(end);
    let frozen = lane.axis.start(lane.frozen);
    let length = if end < lane.frozen {
        // Закреплённая область занимает не более 80% видимой части.
        edge / 0.8
    } else {
        frozen + edge - lane.axis.start(start.max(lane.frozen))
    };
    (lane.view - 3.0).max(1.0) / length.max(1.0)
}

fn align(lane: &mut Lane, start: u32) {
    lane.scroll = (lane.axis.start(start) - lane.frozen_size()).max(0.0);
    lane.clamp();
}
