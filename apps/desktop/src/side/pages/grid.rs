//! Геометрия сетки страниц и место вставки при перетаскивании.

use egui::{Pos2, Rect, Stroke, Ui, pos2};

#[derive(Clone, Copy)]
pub(super) struct Grid {
    pub columns: usize,
    pub height: f32,
    pub width: f32,
    pub origin: Pos2,
}

impl Grid {
    pub fn cell(self, index: usize) -> Rect {
        let x = self.origin.x + (index % self.columns) as f32 * self.width;
        let y = self.origin.y + (index / self.columns) as f32 * self.height;
        Rect::from_min_size(pos2(x, y), egui::vec2(self.width, self.height))
    }

    pub fn gap(self, point: Pos2, count: usize) -> usize {
        let local = point - self.origin;
        if self.columns == 1 {
            return ((local.y / self.height).round() as usize).min(count);
        }
        if local.y < 0. {
            return 0;
        }
        let row = (local.y / self.height).floor() as usize;
        let col = ((local.x / self.width).round() as usize).min(self.columns);
        (row * self.columns + col).min(count)
    }

    pub fn mark(self, ui: &Ui, at: usize, count: usize, stroke: Stroke) {
        let cell = self.cell(at.min(count - 1));
        if self.columns == 1 {
            let y = if at == count {
                cell.bottom()
            } else {
                cell.top()
            };
            ui.painter().hline(cell.x_range(), y, stroke);
        } else {
            let x = if at == count {
                cell.right()
            } else {
                cell.left()
            };
            ui.painter().vline(x, cell.y_range(), stroke);
        }
    }
}
