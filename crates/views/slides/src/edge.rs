//! Прокрутка списка, когда перетаскивание подошло к его краю.

use egui::{Pos2, Ui, vec2};

/// Так близко к краю перетаскивание начинает прокручивать список.
const EDGE: f32 = 36.0;

pub(crate) fn scroll_near_edge(ui: &Ui, point: Pos2) {
    let view = ui.clip_rect();
    let above = (view.top() + EDGE - point.y).clamp(0.0, EDGE);
    let below = (point.y - view.bottom() + EDGE).clamp(0.0, EDGE);
    if above != below {
        ui.scroll_with_delta(vec2(0.0, (above - below) / 3.0));
        ui.ctx().request_repaint();
    }
}
