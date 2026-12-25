//! Преобразование только выбранного растра без растрирования текста страницы.

use image::{ImageFormat, RgbaImage, imageops};
use ro_i18n::{Language, Localize};
use ro_pdf::{Picture, Rect};

use super::Task;

pub(super) fn png(raw: &RgbaImage, language: Language) -> Result<Vec<u8>, String> {
    let mut buffer = std::io::Cursor::new(Vec::new());
    raw.write_to(&mut buffer, ImageFormat::Png).map_err(|_| {
        language
            .pick("Не удалось записать PNG.", "Could not encode the PNG.")
            .to_owned()
    })?;
    Ok(buffer.into_inner())
}

pub(super) fn apply(
    raw: RgbaImage,
    rect: Rect,
    bounds: Rect,
    task: Task,
    language: Language,
) -> Result<(Picture, Rect), String> {
    let invalid = || {
        language
            .pick("Проверьте границы обрезки.", "Check the crop margins.")
            .to_owned()
    };
    let (image, area) = match task {
        Task::Rotate { clockwise } => {
            let image = if clockwise {
                imageops::rotate90(&raw)
            } else {
                imageops::rotate270(&raw)
            };
            let scale = (bounds.width / rect.height)
                .min(bounds.height / rect.width)
                .min(1.);
            let (w, h) = (rect.height * scale, rect.width * scale);
            let x = (rect.x + (rect.width - w) / 2.)
                .min(bounds.width - w)
                .max(0.);
            let y = (rect.y + (rect.height - h) / 2.)
                .min(bounds.height - h)
                .max(0.);
            (image, Rect::new(x, y, w, h))
        }
        Task::Crop([left, top, right, bottom]) => {
            let trim = |side: u32, start: u8, end: u8| {
                let pixels = |percent: u8| (side * u32::from(percent) + 50) / 100;
                let first = pixels(start);
                let size = side.checked_sub(first + pixels(end)).filter(|n| *n > 0)?;
                Some((first, size))
            };
            let (w, h) = raw.dimensions();
            let (x, width) = trim(w, left, right).ok_or_else(invalid)?;
            let (y, height) = trim(h, top, bottom).ok_or_else(invalid)?;
            let (sx, sy) = (rect.width / w as f32, rect.height / h as f32);
            let area = Rect::new(
                rect.x + sx * x as f32,
                rect.y + sy * y as f32,
                sx * width as f32,
                sy * height as f32,
            );
            (
                imageops::crop_imm(&raw, x, y, width, height).to_image(),
                area,
            )
        }
        _ => return Err(invalid()),
    };
    let picture =
        ro_documents::read_picture(png(&image, language)?).map_err(|e| e.localize(language))?;
    Ok((picture, area))
}

#[test]
fn crop_trims_real_pixels_and_moves_the_frame_by_the_same_fraction() {
    let source = RgbaImage::from_fn(20, 10, |x, y| image::Rgba([x as u8, y as u8, 1, 255]));
    let rect = Rect::new(30., 40., 100., 50.);
    let crop = |sides| {
        apply(
            source.clone(),
            rect,
            rect,
            Task::Crop(sides),
            Language::Russian,
        )
    };
    let (picture, area) = crop([10, 20, 25, 30]).unwrap();
    assert_eq!(area, Rect::new(40., 50., 65., 25.));
    let image = image::load_from_memory(&picture.data).unwrap().to_rgba8();
    assert_eq!(image.dimensions(), (13, 5));
    assert_eq!(image.get_pixel(0, 0).0, [2, 2, 1, 255]);
    assert_eq!(image.get_pixel(12, 4).0, [14, 6, 1, 255]);
    assert!(crop([50, 0, 50, 0]).is_err());
    assert!(crop([0, 49, 0, 50]).is_err());
}
