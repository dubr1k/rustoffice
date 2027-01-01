//! Прямые каналы RGBA, с поворотом и отражением как на странице.

use hayro_interpret::hayro_syntax::object::{Name, Stream};
use hayro_interpret::kurbo::Affine;
use hayro_interpret::{Image, ImageData, LumaData, Paint};
use image::metadata::Orientation;
use image::{DynamicImage, GrayImage, RgbImage, Rgba, RgbaImage};
use ro_i18n::Phrase;
use ro_paper::Pixels;
use ro_pdf::Picture;

use super::{project::Window, unavailable};
use crate::PdfError;
use crate::picture::{self, MAX_BYTES, MAX_SIDE};

pub(super) fn check(width: u32, height: u32) -> Result<(), PdfError> {
    let sides = 1..=MAX_SIDE;
    if sides.contains(&width)
        && sides.contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_BYTES / 4
    {
        Ok(())
    } else {
        Err(PdfError::Picture(Phrase::new(
            "изображение пустое или слишком велико",
            "the image is empty or too large",
        )))
    }
}

pub(super) fn oriented(
    mut image: DynamicImage,
    orientation: u8,
    opacity: f32,
) -> Result<Pixels, PdfError> {
    image.apply_orientation(Orientation::from_exif(orientation).ok_or_else(unavailable)?);
    let mut image = image.into_rgba8();
    if opacity < 1.0 {
        for pixel in image.pixels_mut() {
            pixel[3] = (f32::from(pixel[3]) * opacity).round() as u8;
        }
    }
    Pixels::new(image.width(), image.height(), image.into_raw()).ok_or_else(unavailable)
}

pub(super) fn picture(picture: &Picture, turns: u8, opacity: f32) -> Result<Pixels, PdfError> {
    let (_, _, mut image) = picture::decode(&picture.data)?;
    check(image.width(), image.height())?;
    image.apply_orientation(Orientation::from_exif(picture.orientation).ok_or_else(unavailable)?);
    oriented(image, [1, 6, 3, 8][usize::from(turns % 4)], opacity)
}

/// Направление осей изображения в координатах экрана. Произвольный наклон
/// нельзя представить простым поворотом прямоугольной сетки пикселей.
pub(super) fn orientation(place: Affine) -> Result<u8, PdfError> {
    let [a, b, c, d, _, _] = place.as_coeffs();
    let small = |x: f64, y: f64| x.abs() <= y.abs() * 1e-6;
    if !place.is_finite() || place.determinant() == 0.0 {
        return Err(unavailable());
    }
    let code = if small(b, a) && small(c, d) {
        match (a > 0.0, d > 0.0) {
            (true, true) => 1,
            (false, true) => 2,
            (false, false) => 3,
            (true, false) => 4,
        }
    } else if small(a, b) && small(d, c) {
        match (b > 0.0, c > 0.0) {
            (true, true) => 5,
            (true, false) => 6,
            (false, false) => 7,
            (false, true) => 8,
        }
    } else {
        return Err(unavailable());
    };
    Ok(code)
}

pub(super) fn decode(
    image: Image<'_, '_>,
    place: Affine,
    opacity: f32,
    window: Option<Window>,
) -> Result<Pixels, PdfError> {
    let size = (image.width(), image.height());
    check(size.0, size.1)?;
    let code = orientation(place);
    let clipboard = window.as_ref().is_some_and(|clip| clip.prefer_original);
    if code.is_err() && window.is_none() {
        return Err(unavailable());
    }
    let mut result = Err(unavailable());
    match image {
        Image::Raster(raster) => {
            let dict = raster.stream().dict();
            let soft = dict.contains_key("SMask")
                && dict
                    .get::<Name<'_>>("SMask")
                    .is_none_or(|name| name.as_str() != "None");
            for key in ["SMask", "Mask"] {
                if let Some(mask) = dict.get::<Stream<'_>>(key) {
                    let side = |key: &str, short: &str| {
                        mask.dict()
                            .get::<u32>(short)
                            .or_else(|| mask.dict().get::<u32>(key))
                            .unwrap_or_default()
                    };
                    check(side("Width", "W"), side("Height", "H"))?;
                } else if key == "SMask" && soft {
                    // Основная маска имеет приоритет. Запасная Mask не
                    // подтверждает, что повреждённая SMask применена.
                    return Err(unavailable());
                }
            }
            // Декодер может вернуть только цвет, если повреждена маска.
            // Ни проекция, ни прямое извлечение не должны открыть скрытые участки.
            let masked = soft
                || dict.contains_key("Mask")
                || (dict.contains_key("SMaskInData") && dict.get::<i32>("SMaskInData") != Some(0));
            raster.with_rgba(
                |data, mask| {
                    if !masked || mask.is_some() {
                        result = colors(data, mask);
                    }
                },
                None,
            );
        }
        Image::Stencil(stencil) => {
            stencil.with_stencil(
                |mask, paint| {
                    if let Paint::Color(color) = paint {
                        result = solid(mask, color.to_rgba().to_rgba8());
                    }
                },
                None,
            );
        }
    }
    let source = result?;
    if let Ok(code) = code
        && !clipboard
    {
        return oriented(source.into(), code, opacity);
    }
    if source.dimensions() != size {
        return Err(unavailable());
    }
    window
        .ok_or_else(unavailable)?
        .render(source, place, opacity, code.ok())
}

fn colors(data: ImageData, mask: Option<LumaData>) -> Result<RgbaImage, PdfError> {
    let (width, height) = (data.width(), data.height());
    check(width, height)?;
    let image = match data {
        ImageData::Rgb(rgb) => {
            RgbImage::from_raw(width, height, rgb.data).map(DynamicImage::ImageRgb8)
        }
        ImageData::Luma(gray) => {
            GrayImage::from_raw(width, height, gray.data).map(DynamicImage::ImageLuma8)
        }
    };
    let mut image = image.ok_or_else(unavailable)?.into_rgba8();
    if let Some(mask) = mask {
        check(mask.width, mask.height)?;
        // Маска может быть меньшего разрешения, но занимает ту же область.
        if mask.interpolate && (width, height) != (mask.width, mask.height) {
            let gray =
                GrayImage::from_raw(mask.width, mask.height, mask.data).ok_or_else(unavailable)?;
            let center = |at: u32, size: u32| (at as f32 + 0.5) / size as f32;
            for (x, y, pixel) in image.enumerate_pixels_mut() {
                let alpha =
                    image::imageops::sample_bilinear(&gray, center(x, width), center(y, height));
                pixel[3] = alpha.ok_or_else(unavailable)?[0];
            }
            return Ok(image);
        }
        let sample = |at: u32, to: u32, from: u32| (2 * at + 1) * from / (2 * to);
        for (x, y, pixel) in image.enumerate_pixels_mut() {
            let at = sample(y, height, mask.height) * mask.width + sample(x, width, mask.width);
            pixel[3] = *mask.data.get(at as usize).ok_or_else(unavailable)?;
        }
    }
    Ok(image)
}

fn solid(mask: LumaData, [r, g, b, a]: [u8; 4]) -> Result<RgbaImage, PdfError> {
    check(mask.width, mask.height)?;
    let mut image = RgbaImage::new(mask.width, mask.height);
    for (pixel, alpha) in image.pixels_mut().zip(mask.data) {
        let opacity = (u16::from(alpha) * u16::from(a) + 127) / 255;
        *pixel = Rgba([r, g, b, opacity as u8]);
    }
    Ok(image)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_size_and_samples_a_smaller_mask() {
        assert!(check(16_385, 1).is_err());
        assert!(check(16_384, 16_384).is_err());
        let gray = |data: Vec<u8>| LumaData {
            width: data.len() as u32,
            height: 1,
            data,
            interpolate: false,
            scale_factors: (1.0, 1.0),
        };
        let raster = ImageData::Luma(gray(vec![1, 2, 3, 4]));
        let result = colors(raster, Some(gray(vec![56, 175]))).unwrap();
        assert_eq!(
            result.into_raw(),
            [1, 1, 1, 56, 2, 2, 2, 56, 3, 3, 3, 175, 4, 4, 4, 175]
        );
    }
}
