//! Строки списка со столбцами.

use egui::{
    Color32, FontSelection, Rect, Role, ScrollArea, Sense, Ui, UiBuilder, WidgetInfo, vec2,
};
use ro_automation::Item;
use ro_view_kit::{SCREEN_PER_POINT, rgb};

/// Ширина столбца, если её не задали.
const COLUMN: f32 = 72.0 * SCREEN_PER_POINT;

pub(super) struct Picked {
    pub row: usize,
    pub is_double: bool,
}

/// Рисует строки и возвращает нажатую.
pub(super) fn list(ui: &mut Ui, item: &Item, area: Rect, salt: usize) -> Option<Picked> {
    let mut picked = None;
    let count = usize::from(item.control.columns.max(1));
    let widths: Vec<f32> = (0..count)
        .map(|at| match item.control.widths.get(at).copied().flatten() {
            Some(own) => own as f32 * SCREEN_PER_POINT,
            None if count == 1 => area.width(),
            None => COLUMN,
        })
        .collect();
    let width = widths.iter().sum::<f32>().max(area.width() - 2.0);
    let ink = item.control.color.map_or(Color32::BLACK, rgb);
    let font = FontSelection::Default.resolve(ui.style());
    let height = ui.fonts_mut(|fonts| fonts.row_height(&font)) + 4.0;
    ui.scope_builder(UiBuilder::new().max_rect(area), |ui| {
        ui.shrink_clip_rect(area);
        let scroll = ScrollArea::both()
            .id_salt(("rows", salt))
            .max_height(area.height())
            .auto_shrink([false, false]);
        scroll.show_rows(ui, height, item.rows.len(), |ui, rows| {
            for row in rows {
                // Клавиша Tab обходит список целиком, а не по строкам.
                let (rect, response) = ui.allocate_exact_size(vec2(width, height), Sense::CLICK);
                let is_chosen = item.chosen.binary_search(&row).is_ok();
                let cells = &item.rows[row];
                response.widget_info(|| {
                    let text = cells.join(", ");
                    WidgetInfo::selected(Role::ListBoxOption, true, is_chosen, text)
                });
                let selection = ui.visuals().selection;
                if is_chosen {
                    ui.painter().rect_filled(rect, 0.0, selection.bg_fill);
                }
                let mut left = rect.left();
                for (cell, width) in cells.iter().zip(&widths) {
                    let place = Rect::from_min_size(
                        egui::pos2(left, rect.top()),
                        vec2(*width, rect.height()),
                    );
                    left += width;
                    if *width < 1.0 {
                        continue;
                    }
                    let painter = ui.painter_at(place.intersect(ui.clip_rect()));
                    let start = place.left_center() + vec2(3.0, 0.0);
                    painter.text(start, egui::Align2::LEFT_CENTER, cell, font.clone(), ink);
                }
                if response.double_clicked() {
                    picked = Some(Picked {
                        row,
                        is_double: true,
                    });
                } else if response.clicked() {
                    picked = Some(Picked {
                        row,
                        is_double: false,
                    });
                }
            }
        });
    });
    picked
}
