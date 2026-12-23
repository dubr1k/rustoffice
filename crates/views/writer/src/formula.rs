//! Образец формулы: так она будет выглядеть на странице.

use egui::text::TextFormat;
use egui::{FontId, Sense, Ui, vec2};
use ro_view_kit::Kit;
use ro_writer::Equation;

/// Кегль образца в точках окна.
const SIZE: f32 = 16.0;

/// Рисует формулу по ширине панели. `name` читает программа чтения с экрана.
pub fn formula_sample(ui: &mut Ui, kit: &mut Kit, equation: &Equation, name: &str) {
    let text = TextFormat::simple(FontId::proportional(SIZE), kit.colors.text);
    let width = ui.available_width().max(SIZE);
    let ctx = ui.ctx().clone();
    let drawing = ro_equations_view::fit(&ctx, &mut kit.fonts, equation, &text, true, width);
    let height = drawing.up() + drawing.down();
    let (rect, response) = ui.allocate_exact_size(vec2(width, height + 8.0), Sense::hover());
    let left = rect.center().x - drawing.width() / 2.0;
    let origin = egui::pos2(left.max(rect.left()), rect.top() + 4.0 + drawing.up());
    drawing.paint(ui.painter(), origin);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Image, true, name));
}
