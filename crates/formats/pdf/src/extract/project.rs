//! Копия наклонного объекта в координатах видимой страницы. Отрисовки
//! страницы здесь нет: даже в углах рамки соседний текст попасть не может.

use hayro_interpret::kurbo::{Affine, BezPath, PathEl, Point, Rect};
use image::{Rgba, RgbaImage};
use ro_paper::Pixels;

use super::{pixels, unavailable};
use crate::PdfError;

pub(super) struct Window {
    pub prefer_original: bool,
    pub page: Rect,
    pub clip: Rect,
}

// У вложенной формы BBox приходит путём даже при прямых углах. Для кривых,
// дырок и повёрнутых вырезок ограничивающая рамка не является самой вырезкой.
pub(super) fn rectangle(path: &BezPath) -> Option<Rect> {
    use PathEl::{ClosePath, LineTo, MoveTo};
    let [MoveTo(a), LineTo(b), LineTo(c), LineTo(d), ClosePath] = path.elements() else {
        return None;
    };
    if (a.x == b.x && b.y == c.y && c.x == d.x && d.y == a.y)
        || (a.y == b.y && b.x == c.x && c.y == d.y && d.x == a.x)
    {
        Some(Rect::from_points(*a, *c))
    } else {
        None
    }
}

fn inside(area: Rect, point: Point) -> bool {
    point.x >= area.x0 && point.x < area.x1 && point.y >= area.y0 && point.y < area.y1
}

impl Window {
    pub fn render(
        self,
        mut source: RgbaImage,
        transform: Affine,
        opacity: f32,
        orientation: Option<u8>,
    ) -> Result<Pixels, PdfError> {
        let [a, b, c, d, _, _] = transform.as_coeffs();
        let det = transform.determinant().abs();
        let (u, v) = (a.hypot(b), c.hypot(d));
        if !transform.is_finite()
            || !det.is_finite()
            || det <= u * v * 1e-6
            || !(0.0..=1.0).contains(&opacity)
            || opacity == 0.
        {
            return Err(unavailable());
        }
        let bounds = Rect::new(
            0.,
            0.,
            f64::from(source.width()),
            f64::from(source.height()),
        );
        let full = transform.transform_rect_bbox(bounds);
        let frame = full.intersect(self.page);
        let clip = self.clip.intersect(frame);
        if !full.is_finite() || !clip.is_finite() || clip.width() <= 0. || clip.height() <= 0. {
            return Err(unavailable());
        }
        // Целый рисунок копируем без потери разрешения. Поворот на прямой
        // угол и отражение не требуют интерполяции.
        if self.prefer_original
            && clip == full
            && (orientation.is_some() || transform.determinant() > 0.)
            && (a * c + b * d).abs() <= u * v * 1e-5
        {
            let mut visible = false;
            for pixel in source.pixels_mut() {
                pixel[3] = (f32::from(pixel[3]) * opacity).round() as u8;
                if pixel[3] == 0 {
                    *pixel = Rgba([0; 4]);
                } else {
                    visible = true;
                }
            }
            if !visible {
                return Err(unavailable());
            }
            return pixels::oriented(source.into(), orientation.unwrap_or(1), 1.);
        }
        // Сохраняем наиболее подробную ось исходного растра. У крошечного
        // значка нужно несколько точек, чтобы были видны углы поворота.
        let density = (u.max(v) / det).max(16. / full.width().max(full.height()));
        let width = (frame.width() * density).ceil() as u32;
        let height = (frame.height() * density).ceil() as u32;
        pixels::check(width, height)?;
        let back = transform.inverse();
        if !back.is_finite() {
            return Err(unavailable());
        }

        // Отсекаем невидимые данные до интерполяции: даже соседняя точка
        // за CropBox или вырезкой не должна подкрасить видимую сторону.
        if clip != full {
            for (x, y, pixel) in source.enumerate_pixels_mut() {
                let center = Point::new(f64::from(x) + 0.5, f64::from(y) + 0.5);
                if !inside(clip, transform * center) {
                    *pixel = Rgba([0; 4]);
                }
            }
        }
        let step_x = frame.width() / f64::from(width);
        let step_y = frame.height() / f64::from(height);
        let mut visible = false;
        let result = RgbaImage::from_fn(width, height, |x, y| {
            let at = Point::new(
                frame.x0 + (f64::from(x) + 0.5) * step_x,
                frame.y0 + (f64::from(y) + 0.5) * step_y,
            );
            let sample = back * at;
            if !inside(clip, at) || !inside(bounds, sample) {
                return Rgba([0; 4]);
            }
            let pixel = interpolate(&source, sample, opacity);
            visible |= pixel[3] != 0;
            pixel
        });
        if !visible {
            return Err(unavailable());
        }
        Pixels::new(width, height, result.into_raw()).ok_or_else(unavailable)
    }
}

// Интерполируем цвет с учётом альфа-канала и возвращаем прямой RGBA.
// Под полностью прозрачными точками не остаётся даже исходного RGB.
fn interpolate(source: &RgbaImage, point: Point, opacity: f32) -> Rgba<u8> {
    let pair = |coordinate: f64, length: u32| {
        let p = (coordinate - 0.5).clamp(0., f64::from(length - 1));
        let lo = p.floor() as u32;
        let part = p.fract() as f32;
        [(lo, 1. - part), ((lo + 1).min(length - 1), part)]
    };
    let mut color = [0f32; 3];
    let mut alpha = 0f32;
    for (y, wy) in pair(point.y, source.height()) {
        for (x, wx) in pair(point.x, source.width()) {
            let pixel = source.get_pixel(x, y);
            let weight = wy * wx * f32::from(pixel[3]);
            alpha += weight;
            for (channel, value) in color.iter_mut().zip(pixel.0) {
                *channel += weight * f32::from(value);
            }
        }
    }
    let a = (opacity * alpha).round() as u8;
    if a == 0 {
        return Rgba([0; 4]);
    }
    let [r, g, b] = color.map(|value| (value / alpha).round() as u8);
    Rgba([r, g, b, a])
}
