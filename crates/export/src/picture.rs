//! Страницы готового PDF в виде изображений.

use std::sync::Arc;

use image::codecs::png::PngEncoder;
use image::{ExtendedColorType, ImageEncoder};
use ro_render_pdf::{Image, Renderer};
use ro_tasks::Cancel;

use crate::{ExportError, Exported, Progress};

/// `numbers` — номера страниц исходного документа, по одному на страницу PDF.
pub(crate) fn pages(
    pdf: Arc<[u8]>,
    numbers: &[usize],
    dpi: u32,
    cancel: &Cancel,
    progress: Progress<'_>,
) -> Result<Vec<Exported>, ExportError> {
    let renderer = Renderer::open(pdf)?;
    let mut output = Vec::with_capacity(numbers.len());
    for (index, number) in numbers.iter().enumerate() {
        cancel.check()?;
        progress(index, numbers.len());
        let image = renderer.page(index, dpi as f32 / 72.0)?;
        output.push(Exported {
            page: Some(number + 1),
            bytes: png(&image)?,
        });
    }
    Ok(output)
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
