//! Готовые оттиски и подпись с клавиатуры. На выходе обычный прозрачный
//! PNG с рисунком, не зависящим от шрифтов получателя и масштаба экрана.

use egui::{Color32, FontDefinitions, FontId, epaint::text::Fonts};
use image::{ImageFormat, Rgba, RgbaImage};
use ro_i18n::Phrase;
use ro_pdf::Picture;

pub(super) const TEMPLATES: [(Phrase, [u8; 3]); 3] = [
    (Phrase::new("Согласовано", "Approved"), [15, 113, 75]),
    (Phrase::new("Копия", "Copy"), [26, 74, 145]),
    (Phrase::new("На доработку", "Needs revision"), [168, 48, 34]),
];
pub(super) const SIGNATURE: [u8; 3] = [23, 58, 143];
pub(super) const MAX_CHARS: usize = 48;
const INVALID: Phrase = Phrase::new(
    "Введите подпись одной строкой до 48 знаков. Используйте буквы, которые есть во встроенном шрифте.",
    "Use one line of up to 48 characters supported by the built-in font.",
);
const FAILED: Phrase = Phrase::new(
    "Не удалось создать рисунок.",
    "Could not create the drawing.",
);

pub(super) fn render(text: &str, [r, g, b]: [u8; 3], framed: bool) -> Result<Picture, Phrase> {
    if text.trim().is_empty()
        || text.chars().count() > MAX_CHARS
        || text.chars().any(char::is_control)
    {
        return Err(INVALID);
    }
    let text = text.trim();
    // Свой небольшой атлас. Из него нужны только маски букв, без растра окна.
    let mut fonts = Fonts::new(Default::default(), FontDefinitions::default());
    let font = FontId::proportional(64.);
    if !fonts.has_glyphs(&font, text) {
        return Err(INVALID);
    }
    let line =
        fonts
            .with_pixels_per_point(1.)
            .layout_no_wrap(text.to_owned(), font, Color32::WHITE);
    let [row] = line.rows.as_slice() else {
        return Err(INVALID);
    };
    let bounds = row.visuals.mesh_bounds;
    if !bounds.is_finite()
        || !bounds.is_positive()
        || bounds.width() > 3500.
        || bounds.height() > 160.
    {
        return Err(INVALID);
    }
    let atlas = fonts.texture_atlas().image();
    let pad = if framed { 22 } else { 6 };
    let lean = if framed { 0.0 } else { 0.23 };
    let width = (bounds.width() + bounds.height() * lean).ceil() as u32 + pad * 2;
    let height = bounds.height().ceil() as u32 + pad * 2;
    let mut image = RgbaImage::new(width, height);
    for glyph in &row.glyphs {
        let uv = glyph.uv_rect;
        let offset = glyph.pos + uv.offset - bounds.min;
        for v in uv.min[1]..uv.max[1] {
            let y = offset.y.round() + f32::from(v - uv.min[1]);
            let shift = (bounds.height() - y) * lean;
            for u in uv.min[0]..uv.max[0] {
                let x = offset.x.round() + f32::from(u - uv.min[0]) + shift;
                let alpha = atlas[(usize::from(u), usize::from(v))].a();
                let pixel = image
                    .get_pixel_mut_checked(pad + x.round() as u32, pad + y as u32)
                    .ok_or(FAILED)?;
                *pixel = Rgba([r, g, b, pixel[3].max(alpha)]);
            }
        }
    }
    if framed {
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let edge = x.min(width - 1 - x).min(y.min(height - 1 - y));
            if matches!(edge, 2..=6 | 11..=12) {
                *pixel = Rgba([r, g, b, 255]);
            }
        }
    }
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, ImageFormat::Png)
        .map_err(|_| FAILED)?;
    ro_documents::read_picture(bytes.into_inner()).map_err(|_| FAILED)
}
