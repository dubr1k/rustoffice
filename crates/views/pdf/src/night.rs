//! Палитра чтения. Применяется только при подготовке экранной текстуры
//! в потоке растеризации. Для печати и копирования используется исходный PDF.

use egui::{Color32, ColorImage};
use ro_pdf::{AnnotationKind, Page, Rect};
use ro_render_pdf::Image;

pub(crate) const CANVAS: Color32 = Color32::from_rgb(16, 18, 22);
pub(crate) const PAPER: Color32 = Color32::from_rgb(32, 36, 42);
pub(crate) const INK: Color32 = Color32::from_rgb(237, 235, 227);

/// Серый текст и сглаживание букв переводятся в ту же шкалу, что и бумага.
/// У насыщенных цветов сохраняем порядок каналов и осветляем тёмные чернила.
pub(crate) fn color([r, g, b]: [u8; 3]) -> Color32 {
    if [r, g, b] == [255; 3] {
        return PAPER;
    }
    if [r, g, b] == [0; 3] {
        return INK;
    }
    let peak = r.max(g).max(b);
    let span = peak - r.min(g).min(b);
    let gain = 160_u8.saturating_sub(peak);
    let channel = |value: u8| value + gain;
    if span >= 48 {
        return Color32::from_rgb(channel(r), channel(g), channel(b));
    }
    let brightness = (u16::from(r) + 2 * u16::from(g) + u16::from(b)) / 4;
    let weight = u16::from(span.saturating_sub(8)) * 255 / 40;
    let mix = |original: u8, ink: u8, paper: u8| {
        let gray = u16::from(ink) - brightness * u16::from(ink - paper) / 255;
        ((gray * (255 - weight) + u16::from(channel(original)) * weight) / 255) as u8
    };
    Color32::from_rgb(
        mix(r, INK.r(), PAPER.r()),
        mix(g, INK.g(), PAPER.g()),
        mix(b, INK.b(), PAPER.b()),
    )
}

/// Фон отрисовщика непрозрачен. Для обычных страниц нужна только одна
/// конверсия RGBA в Color32 без промежуточного буфера.
pub(super) fn image(
    source: &Image,
    page: Option<&Page>,
    turns: u8,
    region: Option<Rect>,
    scale: f32,
) -> ColorImage {
    let pixels = source
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .map(|p| color([p[0], p[1], p[2]]));
    let mut image = ColorImage::new([source.width, source.height], pixels.collect());
    if let Some(page) = page {
        illustrations(
            &mut image,
            source,
            page,
            turns,
            region.unwrap_or_default(),
            scale,
        );
    }
    image
}

/// Фотографии внутри страницы и штампы оставляем в исходных цветах.
/// Снимок почти во весь лист считаем сканом и переводим вместе с текстом.
fn illustrations(
    image: &mut ColorImage,
    source: &Image,
    page: &Page,
    turns: u8,
    region: Rect,
    scale: f32,
) {
    let size = (page.width, page.height);
    let turn = (turns + 4 - page.turns % 4) % 4;
    let photos = page
        .shown_images()
        .map(|(_, rect)| rect)
        .filter(|rect| rect.width * rect.height < 0.75 * page.width * page.height);
    let stamps = page
        .annotations
        .iter()
        .filter(|mark| mark.kind == AnnotationKind::Stamp)
        .map(|mark| &mark.rect);
    // Даже у файла с тысячами наложенных друг на друга объектов вторично
    // обрабатываем не более одной площади растра.
    let mut left = image.pixels().len();
    for rect in photos.chain(stamps) {
        let area = rect.turned_by(turn, size);
        let x = |v: f32| (((v - region.x) * scale).round() as usize).min(source.width);
        let y = |v: f32| (((v - region.y) * scale).round() as usize).min(source.height);
        let cols = x(area.x)..x(area.right());
        let rows = y(area.y)..y(area.bottom());
        if cols.is_empty() || rows.is_empty() {
            continue;
        }
        let count = rows.len() * cols.len();
        if count > left {
            break;
        }
        left -= count;
        for row in rows {
            let at = row * source.width;
            let part = at + cols.start..at + cols.end;
            let bytes = &source.pixels[4 * part.start..4 * part.end];
            for (point, pixel) in image.pixels_mut()[part]
                .iter_mut()
                .zip(bytes.as_chunks::<4>().0)
            {
                *point = Color32::from_rgb(pixel[0], pixel[1], pixel[2]);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paper_becomes_dark_and_strokes_are_light_without_reversing_red_and_blue() {
        assert_eq!(color([255; 3]), PAPER);
        assert_eq!(color([0; 3]), INK);
        assert!(INK.g() - PAPER.g() > 180);
        for value in 1..=255 {
            assert!(color([value; 3]).g() <= color([value - 1; 3]).g());
        }
        let red = color([120, 0, 0]);
        assert!(red.r() > red.b() && red.r() > red.g());
        let blue = color([0, 25, 100]);
        assert!(blue.b() > blue.r() && blue.b() > blue.g());
    }

    #[test]
    fn illustration_and_scan_have_distinct_treatment_in_a_zoomed_region() {
        let mut page = Page::blank(10., 10.);
        page.images.push(page.bounds());
        page.images.push(Rect::new(4., 1., 1., 2.));
        let source = Image {
            width: 4,
            height: 2,
            pixels: vec![255; 32],
        };
        let region = Some(Rect::new(3., 1., 2., 1.));
        let shown = image(&source, Some(&page), 0, region, 2.);
        assert_eq!(
            shown.pixels(),
            [PAPER, PAPER, Color32::WHITE, Color32::WHITE].repeat(2)
        );
        assert_eq!(source.pixels, vec![255; 32]);
    }
}
