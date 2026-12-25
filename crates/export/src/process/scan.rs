//! Изменяем только исходный растр, без повторного рендеринга документа.

use super::{ExportError, PdfProcess, Progress, book, inside, invalid, perspective, skew};
use image::{
    ExtendedColorType, ImageEncoder, RgbaImage,
    codecs::{jpeg::JpegEncoder, png::PngEncoder},
};
use ro_i18n::Phrase;
use ro_pdf::{Document, Page, PdfSession, Rect};
use ro_pdf_format::{PageFrame, PdfFile, read_picture};
use ro_tasks::Cancel;

fn not_scan() -> ExportError {
    ExportError::Processing(Phrase::new(
        "Выберите сканы с одним изображением на весь лист, без текста, пометок, ссылок и полей",
        "Select scans with one full-page image and no text, annotations, links or fields",
    ))
}

pub(super) fn check(page: &Page) -> Result<Rect, ExportError> {
    let [area] = page.images.as_slice() else {
        return Err(not_scan());
    };
    if !page.text.is_empty()
        || !page.ocr.is_empty()
        || !page.annotations.is_empty()
        || !page.links.is_empty()
        || page.has_form_data
        || !page.widgets.is_empty()
        || [
            area.x,
            area.y,
            area.width - page.width,
            area.height - page.height,
        ]
        .iter()
        .any(|v| v.abs() > 0.05)
    {
        return Err(not_scan());
    }
    Ok(*area)
}

pub(super) fn filter(
    file: PdfFile,
    doc: Document,
    pages: &[usize],
    action: PdfProcess,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Vec<u8>, ExportError> {
    for &index in pages {
        check(&doc.pages[index])?;
    }
    let mut session = PdfSession::new(doc);
    let mut budget = 256usize << 20;
    for (n, &index) in pages.iter().enumerate() {
        cancel.check()?;
        progress(n, pages.len());
        let page = &session.model().pages[index];
        let area = check(page)?;
        let mut raster = original(&file, page)?;
        match action {
            PdfProcess::Clean(sides) => {
                let keep = inside(page, sides)?;
                let (w, h) = raster.dimensions();
                for (x, y, p) in raster.enumerate_pixels_mut() {
                    let x = (x as f32 + 0.5) * area.width / w as f32;
                    let y = (y as f32 + 0.5) * area.height / h as f32;
                    if x < keep.x || x >= keep.right() || y < keep.y || y >= keep.bottom() {
                        p.0 = [255; 4];
                    }
                }
            }
            PdfProcess::Color | PdfProcess::Mono => {
                enhance(&mut raster, action == PdfProcess::Mono, cancel)?
            }
            PdfProcess::Deskew => raster = skew::straighten(&raster, cancel)?,
            PdfProcess::Perspective(corners) => {
                raster = perspective::correct(raster, corners, cancel)?
            }
            PdfProcess::Book { right, bend } => book::correct(&mut raster, right, bend, cancel)?,
            PdfProcess::Compress(_) => (),
            _ => return Err(invalid()),
        }
        cancel.check()?;
        let quality = match action {
            PdfProcess::Compress(quality) => Some(quality),
            _ => None,
        };
        replace(&mut session, index, raster, area, quality, &mut budget)?;
    }
    cancel.check()?;
    Ok(file.write(session.model())?)
}

fn original(file: &PdfFile, page: &Page) -> Result<RgbaImage, ExportError> {
    let pixels = file.extract_scan(page)?;
    let (w, h) = pixels.size();
    if pixels.rgba().len() > 128 << 20
        || pixels.rgba().as_chunks::<4>().0.iter().any(|p| p[3] != 255)
    {
        return Err(ExportError::Processing(Phrase::new(
            "Скан слишком большой или содержит прозрачность",
            "Scan is too large or contains transparency",
        )));
    }
    RgbaImage::from_raw(w, h, pixels.rgba().to_vec()).ok_or(ExportError::Picture)
}

/// Одних рамок недостаточно. После удаления данных на одном листе
/// с другого можно было бы извлечь весь первоначальный разворот.
pub(super) fn divide(
    file: &PdfFile,
    doc: Document,
    changes: &[(usize, PageFrame)],
    cancel: &Cancel,
) -> Result<Vec<u8>, ExportError> {
    let mut session = PdfSession::new(doc);
    let mut budget = 256usize << 20;
    for pair in changes.chunks(2) {
        cancel.check()?;
        let &[(a, PageFrame::Crop(left)), (b, PageFrame::Crop(right))] = pair else {
            return Err(invalid());
        };
        let page = &session.model().pages[a];
        let raster = original(file, page)?;
        let (w, h) = raster.dimensions();
        let cut = (left.width / page.width * w as f32).round() as u32;
        if cut == 0 || cut >= w {
            return Err(invalid());
        }
        for (index, rect, x, width) in [(a, left, 0, cut), (b, right, cut, w - cut)] {
            cancel.check()?;
            let half = image::imageops::crop_imm(&raster, x, 0, width, h).to_image();
            replace(&mut session, index, half, rect, None, &mut budget)?;
        }
    }
    cancel.check()?;
    Ok(file.write(session.model())?)
}

fn replace(
    session: &mut PdfSession,
    index: usize,
    raster: RgbaImage,
    area: Rect,
    quality: Option<u8>,
    budget: &mut usize,
) -> Result<(), ExportError> {
    let mut data = Vec::new();
    let (w, h) = raster.dimensions();
    if let Some(quality) = quality {
        let rgb = image::DynamicImage::ImageRgba8(raster).into_rgb8();
        JpegEncoder::new_with_quality(&mut data, quality)
            .encode_image(&rgb)
            .map_err(|_| ExportError::Picture)?;
    } else {
        PngEncoder::new(&mut data)
            .write_image(&raster, w, h, ExtendedColorType::Rgba8)
            .map_err(|_| ExportError::Picture)?;
    }
    *budget = budget.checked_sub(data.len()).ok_or(ExportError::Picture)?;
    let edit = session
        .model()
        .swap_image(index, 0, read_picture(data)?, None)
        .map_err(ExportError::Edit)?;
    session.commit(edit).map_err(ExportError::Edit)?;
    // В PDF фактические пропорции листа могут отличаться от отношения сторон растра.
    let edit = session
        .model()
        .place_image(index, 0, area)
        .map_err(ExportError::Edit)?;
    session.commit(edit).map_err(ExportError::Edit)?;
    Ok(())
}

pub(super) fn light(p: &[u8; 4]) -> u8 {
    ((u32::from(p[0]) * 77 + u32::from(p[1]) * 150 + u32::from(p[2]) * 29) >> 8) as u8
}

// По ярким точкам каждой ячейки оцениваем цвет бумаги. Интерполяция
// между центрами ячеек убирает перепады освещения без видимых швов.
fn enhance(image: &mut RgbaImage, mono: bool, cancel: &Cancel) -> Result<(), ExportError> {
    let (w, h) = image.dimensions();
    let side = (w.min(h) / 12).max(64);
    let (cols, rows) = (w.div_ceil(side), h.div_ceil(side));
    let mut whites = Vec::new();
    for row in 0..rows {
        cancel.check()?;
        for col in 0..cols {
            let mut histogram = [0u32; 256];
            let mut total = 0;
            for y in row * side..((row + 1) * side).min(h) {
                for x in col * side..((col + 1) * side).min(w) {
                    histogram[light(&image.get_pixel(x, y).0) as usize] += 1;
                    total += 1;
                }
            }
            let mut sum = 0;
            let white = histogram
                .iter()
                .position(|v| {
                    sum += v;
                    sum * 10 >= total * 9
                })
                .unwrap_or(255);
            whites.push(white.max(100) as f32);
        }
    }
    let coord = |p: u32, count: u32| {
        let v = ((p as f32 + 0.5) / side as f32 - 0.5).clamp(0., (count - 1) as f32);
        (v as u32, (v as u32 + 1).min(count - 1), v.fract())
    };
    for (y, line) in image.rows_mut().enumerate() {
        if y % 128 == 0 {
            cancel.check()?;
        }
        let (a, b, t) = coord(y as u32, rows);
        for (x, p) in line.enumerate() {
            let (i, j, u) = coord(x as u32, cols);
            let across = |row| {
                whites[(row * cols + i) as usize] * (1. - u) + whites[(row * cols + j) as usize] * u
            };
            let paper = across(a) * (1. - t) + across(b) * t;
            if mono {
                let ink = if f32::from(light(&p.0)) < paper * 0.76 {
                    0
                } else {
                    255
                };
                p.0 = [ink, ink, ink, 255];
            } else {
                for channel in &mut p.0[..3] {
                    *channel = ((f32::from(*channel) / paper - 0.04) * 270.).round() as u8;
                }
            }
        }
    }
    Ok(())
}
