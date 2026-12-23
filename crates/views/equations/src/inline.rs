//! Формула внутри строки текста.

use egui::text::{LayoutJob, TextFormat};
use egui::{Context, Pos2, Rect, pos2};
use ro_equations::Equation;
use ro_view_kit::{Fonts, gap};

use crate::{Drawing, draw};

/// Сколько раз уточняется кегль формулы, которая шире строки.
const FITTING: usize = 4;

/// Формула под окружающий текст. Если она шире `width`, кегль уменьшается.
pub fn fit(
    ctx: &Context,
    fonts: &mut Fonts,
    equation: &Equation,
    text: &TextFormat,
    is_display: bool,
    width: f32,
) -> Drawing {
    let mut size = text.font_id.size;
    let mut drawing = draw(ctx, fonts, equation, size, text.color, is_display);
    // Мелкие буквы занимают целые точки, поэтому одного пересчёта мало.
    for _ in 0..FITTING {
        if drawing.width() <= width {
            break;
        }
        size *= width / drawing.width();
        drawing = draw(ctx, fonts, equation, size, text.color, is_display);
    }
    drawing
}

/// Оформление символа, который держит место формулы. Её ось проходит через
/// середину букв, поэтому весь соседний текст тоже ставится посередине строки.
pub fn room(ctx: &Context, drawing: &Drawing, text: &TextFormat) -> TextFormat {
    let base = baseline(ctx, text);
    let half = (drawing.up() - base).max(drawing.down() + base);
    let natural = ctx.fonts_mut(|fonts| fonts.row_height(&text.font_id));
    let line = text.line_height.unwrap_or(natural);
    let height = (2.0 * half + natural * 0.2).max(line);
    gap(ctx, drawing.width().max(2.0), height)
}

/// Левый край базовой линии формулы, для которой отведено место `rect`.
pub fn origin(ctx: &Context, rect: Rect, text: &TextFormat) -> Pos2 {
    pos2(rect.left(), rect.center().y + baseline(ctx, text))
}

/// Насколько базовая линия текста ниже середины строки.
fn baseline(ctx: &Context, text: &TextFormat) -> f32 {
    let format = TextFormat {
        line_height: None,
        ..text.clone()
    };
    let job = LayoutJob::single_section("x".to_owned(), format);
    let galley = ctx.fonts_mut(|fonts| fonts.layout_job(job));
    let glyph = galley.rows.first().and_then(|row| row.glyphs.first());
    glyph.map_or(0.0, |glyph| glyph.font_ascent - glyph.font_height / 2.0)
}
