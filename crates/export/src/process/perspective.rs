//! Выпрямление фотографии листа по четырём углам, заданным пользователем.
//! Из каждого пикселя результата идём в исходный растр, чтобы не было дыр.

use super::ExportError;
use image::{RgbaImage, imageops::interpolate_bilinear};
use ro_i18n::Phrase;
use ro_tasks::Cancel;

pub(super) fn invalid() -> ExportError {
    ExportError::Processing(Phrase::new(
        "Задайте четыре угла выпуклого листа по часовой стрелке от верхнего левого. Координаты в процентах от 0 до 100",
        "Specify four corners of a convex page clockwise from the top left. Use percentages from 0 to 100",
    ))
}

type Point = (f64, f64);

/// Удвоенная ориентированная площадь. Ось Y направлена вниз.
fn triangle(a: Point, b: Point, c: Point) -> f64 {
    (b.0 - a.0) * (c.1 - a.1) - (b.1 - a.1) * (c.0 - a.0)
}

pub(super) struct Quad {
    points: [Point; 4],
    weights: [f64; 4],
}

impl Quad {
    pub(super) fn new(values: [f32; 8]) -> Result<Self, ExportError> {
        if !values.iter().all(|v| (0.0..=100.0).contains(v)) {
            return Err(invalid());
        }
        let [x0, y0, x1, y1, x2, y2, x3, y3] = values.map(|v| f64::from(v) / 100.);
        if x0 >= x1 || x3 >= x2 || y0 >= y3 || y1 >= y2 {
            return Err(invalid());
        }
        let points = [(x0, y0), (x1, y1), (x2, y2), (x3, y3)];
        let [a, b, c, d] = points;
        let weights = [
            triangle(b, c, d),
            triangle(c, d, a),
            triangle(d, a, b),
            triangle(a, b, c),
        ];
        // Все повороты вправо исключают совпавшие вершины, самопересечение
        // и вогнутость. Почти коллинеарные тройки дают неустойчивое деление.
        if weights.iter().any(|area| *area <= 1e-8) {
            return Err(invalid());
        }
        Ok(Self { points, weights })
    }

    fn map(&self, width: f64, height: f64) -> Result<Map, ExportError> {
        // Участок уже одного пикселя нельзя надёжно растянуть на лист.
        for i in 0..4 {
            let from = self.points[i];
            let to = self.points[(i + 1) % 4];
            let edge = ((from.0 - to.0) * width).hypot((from.1 - to.1) * height);
            if edge < 1. || self.weights[i] * width * height < 1. {
                return Err(invalid());
            }
        }
        // В однородных координатах четыре угла образуют параллелограмм,
        // если вес каждой вершины равен площади противолежащего треугольника.
        // Тогда A + C = B + D и весь квадрат задаётся A, B − A и D − A.
        let homogeneous = |i: usize| {
            let (x, y) = self.points[i];
            let k = self.weights[i];
            [k * x, k * y, k]
        };
        let origin = homogeneous(0);
        let difference = |[x, y, k]: [f64; 3]| [x - origin[0], y - origin[1], k - origin[2]];
        Ok(Map {
            origin,
            across: difference(homogeneous(1)),
            down: difference(homogeneous(3)),
        })
    }
}

struct Map {
    origin: [f64; 3],
    across: [f64; 3],
    down: [f64; 3],
}

impl Map {
    fn source(&self, u: f64, v: f64) -> Point {
        let at = |i: usize| self.origin[i] + u * self.across[i] + v * self.down[i];
        // Знаменатель линеен, а во всех четырёх углах строго положителен.
        let depth = at(2);
        // Погрешность округления на краях не должна дать белую кайму.
        ((at(0) / depth).clamp(0., 1.), (at(1) / depth).clamp(0., 1.))
    }
}

pub(super) fn correct(
    image: RgbaImage,
    values: [f32; 8],
    cancel: &Cancel,
) -> Result<RgbaImage, ExportError> {
    cancel.check()?;
    let quad = Quad::new(values)?;
    let (w, h) = image.dimensions();
    if w < 2 || h < 2 {
        return Err(invalid());
    }
    // 0 и 100 процентов соответствуют центрам крайних пикселей.
    let width = f64::from(w - 1);
    let height = f64::from(h - 1);
    let map = quad.map(width, height)?;
    if values == [0., 0., 100., 0., 100., 100., 0., 100.] {
        return Ok(image);
    }
    let mut result = RgbaImage::new(w, h);
    for (y, row) in result.rows_mut().enumerate() {
        cancel.check()?;
        let v = y as f64 / height;
        for (x, pixel) in row.enumerate() {
            if x != 0 && x % 8192 == 0 {
                cancel.check()?;
            }
            let (sx, sy) = map.source(x as f64 / width, v);
            *pixel = interpolate_bilinear(&image, (sx * width) as f32, (sy * height) as f32)
                .ok_or_else(invalid)?;
        }
    }
    cancel.check()?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    const FULL: [f32; 8] = [0., 0., 100., 0., 100., 100., 0., 100.];

    #[test]
    fn perspective_preserves_identity_and_interpolates_a_trapezoid() {
        let cancel = Cancel::default();
        let image = RgbaImage::from_fn(101, 101, |x, y| {
            Rgba([x as u8, y as u8, if x % 2 == 0 { 200 } else { 0 }, 255])
        });
        let same = correct(image.clone(), FULL, &cancel).unwrap();
        assert_eq!(same.as_raw(), image.as_raw());
        let points = [25., 0., 75., 0., 100., 100., 0., 100.];
        let output = correct(image.clone(), points, &cancel).unwrap();
        assert_eq!(output.dimensions(), image.dimensions());
        assert_ne!(output.as_raw(), image.as_raw());
        for ((x, y), (sx, sy)) in [
            ((0, 0), (25, 0)),
            ((100, 0), (75, 0)),
            ((100, 100), (100, 100)),
            ((0, 100), (0, 100)),
        ] {
            assert_eq!(output.get_pixel(x, y), image.get_pixel(sx, sy));
        }
        // Диагонали трапеции пересекаются в трети высоты, а не в половине.
        assert_eq!(output.get_pixel(50, 50).0, [50, 33, 200, 255]);
        // На верхней стороне точка с абсциссой 25,5 делит два пикселя поровну.
        assert_eq!(output.get_pixel(1, 0).0, [26, 0, 100, 255]);
    }

    #[test]
    fn perspective_maps_asymmetric_corners_and_straight_lines() {
        let quad = Quad::new([7., 15., 88., 4., 98., 87., 14., 96.]).unwrap();
        let map = quad.map(355., 719.).unwrap();
        for ((u, v), (x, y)) in [(0., 0.), (1., 0.), (1., 1.), (0., 1.)]
            .into_iter()
            .zip(quad.points)
        {
            let point = map.source(u, v);
            assert!((point.0 - x).abs() < 1e-10);
            assert!((point.1 - y).abs() < 1e-10);
        }
        let a = map.source(0., 0.43);
        let b = map.source(0.7, 0.43);
        let c = map.source(1., 0.43);
        assert!(triangle(a, b, c).abs() < 1e-10);
    }

    #[test]
    fn perspective_checks_cancellation_and_resolution() {
        let cancel = Cancel::default();
        for (w, h) in [(0, 1), (1, 5), (9, 1)] {
            assert!(correct(RgbaImage::new(w, h), FULL, &cancel).is_err());
        }
        let sliver = [0., 0., 1., 0., 1., 100., 0., 100.];
        assert!(correct(RgbaImage::new(21, 51), sliver, &cancel).is_err());
        cancel.cancel();
        assert!(matches!(
            correct(RgbaImage::new(30, 40), FULL, &cancel),
            Err(ExportError::Cancelled)
        ));
    }
}
