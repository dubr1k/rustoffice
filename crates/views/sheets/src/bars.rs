//! Полосы прокрутки. Длина бегунка считается от занятой части листа, а не от
//! миллиона строк: иначе он превратился бы в точку.

use egui::{Rect, Response, Sense, Ui, Vec2, vec2};
use ro_sheets::SheetsSession;

use crate::lane::Lane;
use crate::view::{Areas, SheetsView};

impl SheetsView {
    pub(crate) fn scroll(
        &mut self,
        ui: &mut Ui,
        session: &SheetsSession,
        response: &Response,
        areas: &Areas,
    ) {
        if response.contains_pointer() {
            let mut delta = ui.input(|input| input.smooth_scroll_delta());
            // Колесо с Shift прокручивает вбок там, где система не делает этого сама.
            if delta.x == 0.0 && ui.input(|input| input.modifiers.shift) {
                delta = vec2(delta.y, 0.0);
            }
            if delta.y != 0.0
                && let Some(point) = response.hover_pos()
                && self.scroll_slicer(session, point - areas.cells.min.to_vec2(), delta.y)
            {
                delta = Vec2::ZERO;
            }
            self.columns.scroll -= f64::from(delta.x);
            self.rows.scroll -= f64::from(delta.y);
        }
        bar(ui, &mut self.columns, areas.across, false);
        bar(ui, &mut self.rows, areas.down, true);
        self.columns.clamp();
        self.rows.clamp();
    }
}

fn bar(ui: &mut Ui, lane: &mut Lane, rect: Rect, vertical: bool) {
    let length = f64::from(if vertical {
        rect.height()
    } else {
        rect.width()
    });
    // Занятая часть: то, что уже показывали, и один экран сверх того.
    let used = (lane.scroll + lane.view * 2.0)
        .max(lane.view * 3.0)
        .min(lane.axis.total());
    let share = (lane.view / used).min(1.0);
    let thumb = (length * share).max(28.0).min(length);
    let free = (length - thumb).max(1.0);
    let range = (used - lane.view).max(1.0);
    let offset = lane.scroll / range * free;
    let part = |from: f64, size: f64| match vertical {
        true => Rect::from_min_size(
            rect.min + vec2(0.0, from as f32),
            vec2(rect.width(), size as f32),
        ),
        false => Rect::from_min_size(
            rect.min + vec2(from as f32, 0.0),
            vec2(size as f32, rect.height()),
        ),
    };
    let handle = part(offset, thumb);
    let id = ui.scope_id().with(("scroll", vertical));
    let response = ui.interact(rect, id, Sense::click_and_drag());
    let delta = response.drag_delta();
    let moved = f64::from(if vertical { delta.y } else { delta.x });
    if moved != 0.0 {
        lane.scroll += moved / free * range;
    } else if response.clicked()
        && let Some(point) = response.interact_pointer_pos()
        && !handle.contains(point)
    {
        let before = match vertical {
            true => point.y < handle.top(),
            false => point.x < handle.left(),
        };
        lane.scroll += if before { -lane.view } else { lane.view };
    }
    let visuals = ui.visuals();
    ui.painter().rect_filled(rect, 0.0, visuals.panel_fill);
    let color = match response.hovered() || response.dragged() {
        true => visuals.weak_text_color(),
        false => visuals.weak_text_color().gamma_multiply(0.45),
    };
    let body = match vertical {
        true => handle.shrink2(vec2(3.0, 2.0)),
        false => handle.shrink2(vec2(2.0, 3.0)),
    };
    ui.painter().rect_filled(body, 4.0, color);
}
