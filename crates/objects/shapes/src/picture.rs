//! Замена содержимого рамки. Геометрия вычисляется до поворота и отражения.

use crate::Crop;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PictureFit {
    /// Точные исходные доли обрезки, в том числе у уже растянутого рисунка.
    #[default]
    Keep,
    /// Добавляет поля по двум сторонам.
    Fit,
    /// Убирает излишек по двум сторонам.
    Fill,
}

impl PictureFit {
    pub fn crop(self, old: Crop, frame: (f64, f64), pixels: (u32, u32)) -> Option<Crop> {
        let (w, h) = frame;
        let (x, y) = pixels;
        if x == 0 || y == 0 || !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
            return None;
        }
        if self == Self::Keep {
            return Some(old);
        }
        // Сколько ширин исходника помещается в рамке при подгонке по высоте.
        let ratio = (w / h) * f64::from(y) / f64::from(x);
        let horizontal = (ratio < 1.) == (self == Self::Fill);
        let fraction = if horizontal { ratio } else { ratio.recip() };
        let visible = (100_000.0 * fraction).round();
        if !(1.0..=f64::from(i32::MAX)).contains(&visible) {
            return None;
        }
        let extra = 100_000 - visible as i32;
        let (a, b) = (extra / 2, extra - extra / 2);
        Some(
            if horizontal {
                [a, 0, b, 0]
            } else {
                [0, a, 0, b]
            }
            .into(),
        )
    }
}

/// Допустимые расширения файла после проверки декодером на входе приложения.
pub fn picture_extension(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(&[255, 216, 255]) {
        Some("jpeg")
    } else {
        None
    }
}

pub fn raster_resource(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        ["png", "jpg", "jpeg"]
            .iter()
            .any(|e| ext.eq_ignore_ascii_case(e))
    }) && !name.contains(':')
        && !name.starts_with("//")
}

/// Масштаб при перетаскивании угла с сохранением пропорций. Размер диктует
/// ось, по которой указатель прошёл дальше. Неподвижная ось не мешает сжатию.
pub fn corner_scale(size: (f64, f64), change: (f64, f64), minimum: f64) -> f64 {
    let (w, h) = size;
    if w <= 0. || h <= 0. {
        return 1.;
    }
    let (x, y) = change;
    let delta = if x.abs() >= y.abs() { x / w } else { y / h };
    (1. + delta).max((minimum / w.min(h)).min(1.))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn fit_pads_and_fill_crops_without_stretching() {
        let old = Crop::from([1, 2, 3, 4]);
        let result = |mode: PictureFit, pixels| mode.crop(old, (100., 100.), pixels).unwrap();
        assert_eq!(result(PictureFit::Keep, (2, 1)), old);
        assert_eq!(
            result(PictureFit::Fit, (2, 1)),
            Crop::from([0, -50000, 0, -50000])
        );
        assert_eq!(
            result(PictureFit::Fill, (2, 1)),
            Crop::from([25000, 0, 25000, 0])
        );
        assert_eq!(
            result(PictureFit::Fit, (1, 2)),
            Crop::from([-50000, 0, -50000, 0])
        );
        assert_eq!(
            result(PictureFit::Fill, (1, 2)),
            Crop::from([0, 25000, 0, 25000])
        );
        assert_eq!(PictureFit::Fit.crop(old, (0., 1.), (1, 1)), None);
    }
}
