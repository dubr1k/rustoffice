//! Выпрямление строк у корешка. Направляющая на исходном скане задаёт,
//! откуда брать пиксели горизонтальной строки результата.

use super::{ExportError, PdfProcess};
use image::{RgbaImage, imageops::interpolate_bilinear};
use ro_i18n::Phrase;
use ro_tasks::Cancel;

fn invalid() -> ExportError {
    ExportError::Processing(Phrase::new(
        "Укажите сторону корешка left или right и изгиб от 0,1 до 15% высоты со знаком минус для изгиба вверх. Пример book:left,8",
        "Specify the spine side left or right and a bend of 0.1 to 15% of page height. Use a negative value for upward bends. Example book:left,8",
    ))
}

pub(super) fn parse(args: &str) -> Result<PdfProcess, ExportError> {
    let (side, value) = args.split_once(',').ok_or_else(invalid)?;
    let right = match side.trim() {
        "left" => false,
        "right" => true,
        _ => return Err(invalid()),
    };
    let bend = value.trim().parse().map_err(|_| invalid())?;
    Ok(PdfProcess::Book { right, bend })
}

pub(super) fn validate(bend: f32) -> Result<(), ExportError> {
    (0.1..=PdfProcess::MAX_BOOK_BEND)
        .contains(&bend.abs())
        .then_some(())
        .ok_or_else(invalid)
}

impl PdfProcess {
    pub const MAX_BOOK_BEND: f32 = 15.;

    /// Ордината направляющей на исходном листе для горизонтали y результата.
    /// Координаты в долях ширины и высоты, начало в левом верхнем углу.
    pub fn book_source_y(self, x: f32, y: f32) -> Option<f32> {
        let Self::Book { right, bend } = self else {
            return None;
        };
        if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) {
            return None;
        }
        validate(bend).ok()?;
        Some(source_y(right, bend, f64::from(x), f64::from(y)) as f32)
    }
}

// На середине ширины смещение и его производная равны нулю. По высоте
// концы остаются на месте, а производная не меньше 1 − 4 × 0,15 = 0,4.
// Поэтому строки не меняют порядок и ни один край листа не срезается.
fn source_y(right: bool, bend: f32, x: f64, y: f64) -> f64 {
    let distance = if right { 1. - x } else { x };
    let weight = (1. - 2. * distance).max(0.);
    y + f64::from(bend) * 0.04 * weight * weight * y * (1. - y)
}

pub(super) fn correct(
    image: &mut RgbaImage,
    right: bool,
    bend: f32,
    cancel: &Cancel,
) -> Result<(), ExportError> {
    cancel.check()?;
    validate(bend)?;
    let (w, h) = image.dimensions();
    if w < 3 || h < 3 {
        return Err(ExportError::Processing(Phrase::new(
            "Для коррекции изгиба нужен скан не меньше 3 × 3 пикселей",
            "Book correction requires a scan of at least 3 × 3 pixels",
        )));
    }
    let width = f64::from(w - 1);
    let height = f64::from(h - 1);
    let first = if right { w - w / 2 } else { 0 };
    // Работаем на месте. При положительном изгибе читаем эту же строку
    // либо нижние, при отрицательном идём снизу вверх. X не меняется.
    for row in 1..h - 1 {
        cancel.check()?;
        let y = if bend > 0. { row } else { h - 1 - row };
        let v = f64::from(y) / height;
        for x in first..first + w / 2 {
            let at = source_y(right, bend, f64::from(x) / width, v) * height;
            let pixel =
                interpolate_bilinear(image, x as f32, at as f32).ok_or(ExportError::Picture)?;
            image.put_pixel(x, y, pixel);
        }
    }
    cancel.check()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgba;

    #[test]
    fn book_straightens_both_sides_and_interpolates_between_rows() {
        let original = RgbaImage::from_fn(101, 101, |x, y| {
            Rgba([x as u8, y as u8, if y % 2 == 0 { 0 } else { 200 }, 255])
        });
        let cancel = Cancel::default();
        for (right, bend, edge, quarter, source, mid) in
            [(false, 8., 0, 25, 58, 52), (true, -8., 100, 75, 42, 48)]
        {
            let mut image = original.clone();
            correct(&mut image, right, bend, &cancel).unwrap();
            assert_eq!(image.get_pixel(edge, 50), original.get_pixel(edge, source));
            assert_eq!(
                image.get_pixel(quarter, 50),
                original.get_pixel(quarter, mid)
            );
            for (x, y, p) in image.enumerate_pixels() {
                let outside = if right { x <= 50 } else { x >= 50 };
                if y == 0 || y == 100 || outside {
                    assert_eq!(p, original.get_pixel(x, y));
                }
            }
        }
        let mut image = original;
        correct(&mut image, false, 10., &cancel).unwrap();
        // В четверти ширины изгиб величиной 10 пикселей уменьшается до 2,5.
        assert_eq!(image.get_pixel(25, 50).0, [25, 53, 100, 255]);
    }

    #[test]
    fn book_levels_a_curved_ink_line() {
        let paper = Rgba([255; 4]);
        let ink = Rgba([20, 40, 90, 255]);
        let mut image = RgbaImage::from_pixel(9, 201, paper);
        // Плавное падение первых четырёх столбцов к левому краю.
        for (x, y) in [116, 109, 104, 101, 100, 100, 100, 100, 100]
            .into_iter()
            .enumerate()
        {
            image.put_pixel(x as u32, y, ink);
        }
        correct(&mut image, false, 8., &Cancel::default()).unwrap();
        for x in 0..9 {
            assert_eq!(image.get_pixel(x, 100), &ink);
            assert_eq!(image.get_pixel(x, 98), &paper);
            assert_eq!(image.get_pixel(x, 102), &paper);
        }
    }

    #[test]
    fn book_guides_match_pixels_and_never_cross() {
        let original = RgbaImage::from_fn(40, 81, |x, y| Rgba([x as u8, (y * 3) as u8, 30, 255]));
        for right in [true, false] {
            for bend in [-15., 15.] {
                let action = PdfProcess::Book { right, bend };
                let mut image = original.clone();
                correct(&mut image, right, bend, &Cancel::default()).unwrap();
                for x in 0..40 {
                    let mut previous = -1.;
                    for y in 0..=80 {
                        let at = action
                            .book_source_y(x as f32 / 39., y as f32 / 80.)
                            .unwrap();
                        assert!(at > previous && at <= 1.);
                        previous = at;
                        let actual = f32::from(image.get_pixel(x, y)[1]);
                        assert!((actual - at * 240.).abs() <= 0.501);
                    }
                }
            }
        }
    }

    #[test]
    fn book_rejects_tiny_scans_and_respects_cancellation() {
        let cancel = Cancel::default();
        for (width, height) in [(0, 0), (1, 3), (2, 6), (81, 2)] {
            let mut image = RgbaImage::new(width, height);
            assert!(correct(&mut image, true, 1., &cancel).is_err());
        }
        cancel.cancel();
        let mut image = RgbaImage::new(9, 7);
        assert!(matches!(
            correct(&mut image, true, 1., &cancel),
            Err(ExportError::Cancelled)
        ));
    }
}
