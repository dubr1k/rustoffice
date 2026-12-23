use egui::text::TextFormat;
use egui::{Color32, Context, FontFamily, FontId};

/// Символ, на месте которого рисуется объект.
pub const GAP: &str = "\u{A0}";

/// Оформление символа [`GAP`], при котором он занимает заданное место в тексте.
/// Ширину даёт кегль, высоту — межстрочное расстояние. Межбуквенный интервал
/// не подходит: egui ставит его перед знаком и опускает в начале строки.
pub fn gap(ctx: &Context, width: f32, height: f32) -> TextFormat {
    let sample = FontId::new(100.0, FontFamily::Proportional);
    let own = ctx.fonts_mut(|fonts| fonts.glyph_width(&sample, '\u{A0}'));
    let font_id = FontId::new(sample.size * width / own.max(1.0), sample.family);
    TextFormat {
        line_height: Some(height),
        ..TextFormat::simple(font_id, Color32::TRANSPARENT)
    }
}
