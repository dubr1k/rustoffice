//! Наклон строк оценивается по концентрации тёмных точек на горизонталях.
//! Угол с неубедительным максимумом не применяется.

use super::{ExportError, scan::light};
use image::{Rgba, RgbaImage};
use ro_i18n::Phrase;
use ro_tasks::Cancel;

fn angle(image: &RgbaImage, cancel: &Cancel) -> Result<f32, ExportError> {
    let uncertain = || {
        ExportError::Processing(Phrase::new(
            "Не удалось уверенно определить наклон строк в пределах 5°",
            "No reliable text skew detected within 5°",
        ))
    };
    let (w, h) = image.dimensions();
    let step = ((w as f32 * h as f32 / 160_000.).sqrt() as usize).max(1);
    let mut ink = Vec::new();
    for y in (h / 20..h - h / 20).step_by(step) {
        for x in (w / 20..w - w / 20).step_by(step) {
            if light(&image.get_pixel(x, y).0) < 128 {
                ink.push((x as f32, y as f32));
            }
        }
    }
    if ink.len() < 100 || w < 64 || h < 64 {
        return Err(uncertain());
    }
    let mut bins = vec![0u32; (h + w + 4) as usize];
    let mut scores = Vec::new();
    for tick in -50i32..=50 {
        cancel.check()?;
        let slope = (tick as f32 / 10.).to_radians().tan();
        bins.fill(0);
        for &(x, y) in &ink {
            let at = ((y + (w as f32 * 0.5 - x) * slope + w as f32 * 0.1) / step as f32).round()
                as usize;
            bins[at] += 1;
        }
        let score = bins.iter().map(|n| u64::from(*n).pow(2)).sum::<u64>();
        scores.push((score, tick));
    }
    let &(best, tick) = scores.iter().max().ok_or_else(uncertain)?;
    if best * 100 < scores[50].0 * 105 || tick.abs() <= 1 {
        return Err(uncertain());
    }
    Ok((tick as f32 / 10.).to_radians())
}

pub(super) fn straighten(image: &RgbaImage, cancel: &Cancel) -> Result<RgbaImage, ExportError> {
    let (sin, cos) = angle(image, cancel)?.sin_cos();
    let (w, h) = image.dimensions();
    let (cx, cy) = ((w - 1) as f32 / 2., (h - 1) as f32 / 2.);
    // Вписываем целый повёрнутый прямоугольник с белыми полями.
    let scale = cos + sin.abs() * (cx / cy).max(cy / cx);
    let mut result = RgbaImage::from_pixel(w, h, Rgba([255; 4]));
    for (y, row) in result.rows_mut().enumerate() {
        if y % 64 == 0 {
            cancel.check()?;
        }
        for (x, pixel) in row.enumerate() {
            let (dx, dy) = (x as f32 - cx, y as f32 - cy);
            let u = cx + (dx * cos - dy * sin) * scale;
            let v = cy + (dx * sin + dy * cos) * scale;
            if let Some(color) = image::imageops::interpolate_bilinear(image, u, v) {
                *pixel = color;
            }
        }
    }
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn corrects_sloping_baselines_and_rejects_empty_paper() {
        let mut raster = RgbaImage::from_pixel(600, 400, Rgba([255; 4]));
        let cancel = Cancel::default();
        assert!(straighten(&raster, &cancel).is_err());
        for x in 60..540 {
            for y in (50..340).step_by(25) {
                for n in 0..4 {
                    raster.put_pixel(x, y + n + x / 20, Rgba([0, 0, 0, 255]));
                }
            }
        }
        assert!((angle(&raster, &cancel).unwrap().to_degrees() - 2.86).abs() < 0.25);
        let clean = straighten(&raster, &cancel).unwrap();
        assert!(angle(&clean, &cancel).is_err());
    }
}
