//! Поворот одного растра в координатах страницы. PDF может растянуть картинку
//! по одной из осей. Поворачиваем её видимые пропорции, а не сетку файла.

use image::{Rgba, RgbaImage, imageops};
use ro_i18n::Language;
use ro_pdf::Rect;

// Те же пределы, что у приёмника PNG в ro-pdf-format. Проверяем до выделения
// выходного буфера: у длинной узкой картинки после поворота он бывает огромным.
const MAX_SIDE: u32 = 16_384;
const MAX_RGBA: u64 = 256 << 20;

fn fits(width: u32, height: u32) -> bool {
    (1..=MAX_SIDE).contains(&width)
        && (1..=MAX_SIDE).contains(&height)
        && u64::from(width) * u64::from(height) <= MAX_RGBA / 4
}

pub(super) fn apply(
    mut raw: RgbaImage,
    rect: Rect,
    bounds: Rect,
    tenths: i16,
    opacity: u8,
    language: Language,
) -> Result<(RgbaImage, Rect), String> {
    let too_large = || {
        language
            .pick(
                "Результат слишком велик. Измените угол или уменьшите разрешение исходника.",
                "The result is too large. Change the angle or lower the source resolution.",
            )
            .to_owned()
    };
    let valid = |r: Rect| {
        r.is_finite()
            && r.width > 0.
            && r.height > 0.
            && r.right().is_finite()
            && r.bottom().is_finite()
    };
    if !valid(rect)
        || !valid(bounds)
        || !(-1800..=1800).contains(&tenths)
        || !(1..=100).contains(&opacity)
        || (tenths == 0 && opacity == 100)
    {
        return Err(language
            .pick(
                "Проверьте размеры, угол и непрозрачность изображения.",
                "Check the image dimensions, angle and opacity.",
            )
            .to_owned());
    }
    let (w, h) = raw.dimensions();
    if !fits(w, h) {
        return Err(too_large());
    }
    let (width, height) = (f64::from(rect.width), f64::from(rect.height));
    let (dx, dy) = (f64::from(w) / width, f64::from(h) / height);
    let density = dx.max(dy);
    let (sin, cos) = match tenths {
        0 => (0., 1.),
        900 => (1., 0.),
        -900 => (-1., 0.),
        -1800 | 1800 => (0., -1.),
        _ => (f64::from(tenths) / 10.).to_radians().sin_cos(),
    };
    let wide = width * cos.abs() + height * sin.abs();
    let tall = width * sin.abs() + height * cos.abs();
    let scale = (f64::from(bounds.width) / wide)
        .min(f64::from(bounds.height) / tall)
        .min(1.);
    let (new_w, new_h) = ((wide * scale) as f32, (tall * scale) as f32);
    let center = |old: f32, size: f32, new: f32, min: f32, max: f32| {
        (old + (size - new) / 2.).min(max - new).max(min)
    };
    let area = Rect::new(
        center(rect.x, rect.width, new_w, bounds.x, bounds.right()),
        center(rect.y, rect.height, new_h, bounds.y, bounds.bottom()),
        new_w,
        new_h,
    );
    // Четверти оборота при квадратных пикселях не требуют интерполяции.
    if tenths % 900 == 0 && (dx - dy).abs() <= density * 1e-5 {
        if opacity != 100 {
            for p in raw.pixels_mut() {
                p[3] = ((u16::from(p[3]) * u16::from(opacity) + 50) / 100) as u8;
            }
        }
        let result = match tenths {
            900 => imageops::rotate90(&raw),
            -900 => imageops::rotate270(&raw),
            _ => {
                if tenths != 0 {
                    imageops::rotate180_in_place(&mut raw);
                }
                raw
            }
        };
        return Ok((result, area));
    }

    // Сохраняем детализацию более плотной оси. Точки выходного растра
    // переносим обратным поворотом, поэтому внутри рисунка нет пропусков.
    let (cols, rows) = (
        (wide * density).ceil() as u32,
        (tall * density).ceil() as u32,
    );
    if !fits(cols, rows) {
        return Err(too_large());
    }
    let mut buffer = Vec::new();
    let len = cols as usize * rows as usize * 4;
    buffer.try_reserve_exact(len).map_err(|_| too_large())?;
    buffer.resize(len, 0);
    let mut result = RgbaImage::from_raw(cols, rows, buffer).ok_or_else(too_large)?;
    let scale_x = wide / f64::from(cols);
    let scale_y = tall / f64::from(rows);
    let alpha = f32::from(opacity) / 100.;
    for (col, row, out) in result.enumerate_pixels_mut() {
        let x = (f64::from(col) + 0.5) * scale_x - wide / 2.;
        let y = (f64::from(row) + 0.5) * scale_y - tall / 2.;
        let u = cos * x + sin * y;
        let v = cos * y - sin * x;
        // Внешний край сглаживаем в выходной сетке: при растяжении
        // даже один исходный пиксель может занимать много точек.
        let coverage = |gap: f64| (gap * density + 0.5).clamp(0., 1.) as f32;
        let a = coverage(width / 2. - u.abs()) * coverage(height / 2. - v.abs()) * alpha;
        if a > 0. {
            let at_x = (u * dx + f64::from(w - 1) / 2.) as f32;
            let at_y = (v * dy + f64::from(h - 1) / 2.) as f32;
            *out = sample(&raw, at_x, at_y, a);
        }
    }
    Ok((result, area))
}

/// При интерполяции вклад цвета пропорционален альфа-каналу. Скрытый цвет
/// прозрачных пикселей не даёт ореола. В PNG уходят снова прямые каналы.
fn sample(raw: &RgbaImage, x: f32, y: f32, opacity: f32) -> Rgba<u8> {
    let (last_x, last_y) = (raw.width() - 1, raw.height() - 1);
    let x = x.clamp(0., last_x as f32);
    let y = y.clamp(0., last_y as f32);
    let (x0, y0) = (x as u32, y as u32);
    let (x1, y1) = ((x0 + 1).min(last_x), (y0 + 1).min(last_y));
    let (fx, fy) = (x - x0 as f32, y - y0 as f32);
    let mut sum = [0.; 3];
    let mut alpha = 0.;
    for (i, j, weight) in [
        (x0, y0, (1. - fx) * (1. - fy)),
        (x1, y0, fx * (1. - fy)),
        (x0, y1, (1. - fx) * fy),
        (x1, y1, fx * fy),
    ] {
        let p = raw.get_pixel(i, j);
        let contribution = weight * f32::from(p[3]);
        alpha += contribution;
        for (total, channel) in sum.iter_mut().zip(p.0) {
            *total += contribution * f32::from(channel);
        }
    }
    let a = (alpha * opacity).round() as u8;
    if a == 0 {
        return Rgba([0; 4]);
    }
    let [r, g, b] = sum.map(|n| (n / alpha).round() as u8);
    Rgba([r, g, b, a])
}

#[cfg(test)]
mod tests;
