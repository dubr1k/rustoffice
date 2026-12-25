//! Страницы готового PDF в виде изображений.

use std::sync::Arc;

use image::codecs::jpeg::{JpegEncoder, PixelDensity};
use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder, RgbaImage};
use ro_render_pdf::{Image, Renderer};
use ro_tasks::Cancel;

use crate::{ExportError, Exported, Format, Order, Progress};

/// `numbers` — номера страниц исходного документа, по одному на страницу PDF.
pub(crate) fn pages(
    pdf: Arc<[u8]>,
    numbers: &[usize],
    order: &Order,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Vec<Exported>, ExportError> {
    let renderer = Renderer::open(pdf)?;
    let mut output = Vec::with_capacity(numbers.len());
    for (index, number) in numbers.iter().enumerate() {
        cancel.check()?;
        progress(index, numbers.len());
        let image = renderer.page(index, order.dpi as f32 / 72.0)?;
        cancel.check()?;
        let bytes = match order.format {
            Format::Jpeg => jpeg(image, order.dpi)?,
            _ => png(&image)?,
        };
        cancel.check()?;
        output.push(Exported {
            page: Some(number + 1),
            bytes,
        });
    }
    Ok(output)
}

fn jpeg(image: Image, dpi: u32) -> Result<Vec<u8>, ExportError> {
    // Renderer уже рисует на непрозрачном белом фоне. Кодировщик читает
    // RGB прямо из RGBA, вторая копия всей страницы не нужна.
    let pixels = RgbaImage::from_raw(image.width as u32, image.height as u32, image.pixels)
        .ok_or(ExportError::Picture)?;
    let mut bytes = Vec::new();
    let mut encoder = JpegEncoder::new_with_quality(&mut bytes, 90);
    encoder.set_pixel_density(PixelDensity::dpi(dpi as u16));
    encoder
        .encode_image(&pixels)
        .map_err(|_| ExportError::Picture)?;
    Ok(bytes)
}

pub(crate) fn png(image: &Image) -> Result<Vec<u8>, ExportError> {
    encode(&image.pixels, (image.width as u32, image.height as u32))
}

/// Исходное изображение без рендеринга страницы и изменения размера.
pub fn encode_png(pixels: &ro_paper::Pixels) -> Result<Vec<u8>, ExportError> {
    encode(pixels.rgba(), pixels.size())
}

fn encode(rgba: &[u8], size: (u32, u32)) -> Result<Vec<u8>, ExportError> {
    let mut bytes = Vec::new();
    PngEncoder::new(&mut bytes)
        .write_image(rgba, size.0, size.1, ExtendedColorType::Rgba8)
        .map_err(|_| ExportError::Picture)?;
    Ok(bytes)
}
