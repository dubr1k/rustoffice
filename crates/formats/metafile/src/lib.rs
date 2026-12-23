//! Рисунки Windows: WMF и EMF.
//!
//! Файл — запись вызовов GDI. Здесь она проигрывается и превращается в список
//! фигур, надписей и растров в пунктах от левого верхнего угла. Программы и
//! внешние файлы из записи не вызываются. Незнакомые записи пропускаются, на
//! это указывает [`Drawing::is_partial`].

mod arcs;
mod bitmap;
mod canvas;
mod drawing;
mod emf;
mod letters;
mod objects;
mod reader;
mod wmf;

use std::borrow::Cow;
use std::io::Read;

use flate2::read::GzDecoder;

pub use drawing::{
    Dash, Drawing, Fill, Horizontal, Item, Lettering, Matrix, Pixels, Shape, Step, Stroke, Vertical,
};

/// Предел разбираемого файла.
const MAX_FILE: usize = 64 << 20;

/// Читает рисунок без сжатия. `None` — это не рисунок Windows, он повреждён или
/// в нём нечего показать.
pub fn read(bytes: &[u8]) -> Option<Drawing> {
    if bytes.len() > MAX_FILE {
        return None;
    }
    let drawing = match emf::is_known(bytes) {
        true => emf::read(bytes),
        false => wmf::read(bytes),
    }?;
    let is_sized = |side: f64| side.is_finite() && side > 0.0;
    let is_whole = is_sized(drawing.size.0) && is_sized(drawing.size.1);
    (is_whole && !drawing.items.is_empty()).then_some(drawing)
}

/// Снимает сжатие, с которым рисунок лежит в документе (`.wmz`, `.emz`). Файл
/// без сжатия возвращается как есть. `None` — он повреждён или слишком велик.
pub fn unpack(bytes: &[u8]) -> Option<Cow<'_, [u8]>> {
    if !bytes.starts_with(&[0x1F, 0x8B]) {
        return (bytes.len() <= MAX_FILE).then_some(Cow::Borrowed(bytes));
    }
    let mut output = Vec::new();
    let mut source = GzDecoder::new(bytes).take(MAX_FILE as u64 + 1);
    source.read_to_end(&mut output).ok()?;
    (output.len() <= MAX_FILE).then_some(Cow::Owned(output))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Рисунок EMF 100×50 мм: миллиметр занимает десять точек.
    fn emf(records: &[(u32, &[i32])]) -> Vec<u8> {
        let mut header = vec![0_i32; 25];
        header[0] = 1;
        header[1] = 100;
        header[8] = 10_000;
        header[9] = 5_000;
        header[10] = 0x464D_4520;
        header[18..22].copy_from_slice(&[2000, 1000, 200, 100]);
        for (kind, values) in records {
            header.push(*kind as i32);
            header.push(8 + values.len() as i32 * 4);
            header.extend_from_slice(values);
        }
        header.extend([14, 20, 0, 0, 20]);
        header.into_iter().flat_map(i32::to_le_bytes).collect()
    }

    /// Рисунок WMF в дюйм стороной с окном 1000×1000.
    fn wmf(records: &[(u16, &[i16])]) -> Vec<u8> {
        let mut words = vec![
            0xCDD7_u16 as i16,
            0x9AC6_u16 as i16,
            0,
            0,
            0,
            1000,
            1000,
            1000,
        ];
        words.extend([0, 0, 0]);
        words.extend([1, 9, 0x300, 0, 0, 0, 0, 0, 0]);
        for (kind, values) in records {
            words.extend([values.len() as i16 + 3, 0, *kind as i16]);
            words.extend_from_slice(values);
        }
        words.extend([3, 0, 0]);
        words.into_iter().flat_map(i16::to_le_bytes).collect()
    }

    fn points(shape: &Shape) -> Vec<[f64; 2]> {
        let Shape::Path { steps, .. } = shape else {
            return Vec::new();
        };
        let points = steps.iter().filter_map(|step| match step {
            Step::Move(to) | Step::Line(to) | Step::Curve(_, _, to) => Some(to.map(f64::round)),
            Step::Close => None,
        });
        points.collect()
    }

    #[test]
    fn enhanced_metafile_is_played_in_points() {
        // Красная кисть, без линии, прямоугольник 0…254 точки — дюйм.
        let bytes = emf(&[
            (39, &[1, 0, 0x0000_00FF, 0]),
            (37, &[1]),
            (37, &[0x8000_0008_u32 as i32]),
            (43, &[0, 0, 254, 254]),
        ]);
        let drawing = read(&bytes).unwrap();
        assert_eq!(drawing.size.0.round(), 283.0);
        assert!(!drawing.is_partial);
        let shape = &drawing.items[0].shape;
        assert_eq!(points(shape)[2], [72.0, 72.0]);
        let Shape::Path { fill, stroke, .. } = shape else {
            panic!("ожидался контур");
        };
        assert_eq!(fill.map(|fill| fill.color), Some([255, 0, 0]));
        assert_eq!(*stroke, None);
    }

    #[test]
    fn windows_metafile_stretches_its_window() {
        let bytes = wmf(&[
            (0x020B, &[0, 0]),
            (0x020C, &[1000, 1000]),
            // Прямоугольник: низ, право, верх, лево.
            (0x041B, &[1000, 500, 0, 0]),
            // «Да» кириллицей.
            (
                0x02FB,
                &[-100, 0, 0, 0, 400, 0, 0xCC00_u16 as i16, 0, 0, 0x41, 0],
            ),
            (0x012D, &[0]),
            (0x0521, &[2, i16::from_le_bytes([0xC4, 0xE0]), 500, 0]),
        ]);
        let drawing = read(&bytes).unwrap();
        assert_eq!(drawing.size, (72.0, 72.0));
        assert_eq!(points(&drawing.items[0].shape)[2], [36.0, 72.0]);
        let Shape::Text(text) = &drawing.items[1].shape else {
            panic!("ожидалась надпись");
        };
        assert_eq!((text.text.as_str(), text.size), ("Да", 100.0));
        assert_eq!(text.place.apply([0.0, 0.0]), [0.0, 36.0]);
    }

    #[test]
    fn damaged_files_are_refused_without_panic() {
        let bytes = emf(&[(43, &[0, 0, 254, 254]), (3, &[0, 0, 0, 0, i32::MAX, 1])]);
        for length in 0..bytes.len() {
            let _ = read(&bytes[..length]);
        }
        assert!(read(&bytes).unwrap().is_partial);
        assert!(read(b"GIF89a").is_none());
        assert!(unpack(&[0x1F, 0x8B, 0, 0]).is_none());
        let bytes = wmf(&[(0x0324, &[i16::MAX, 1]), (0x0F43, &[0; 12])]);
        for length in 0..bytes.len() {
            let _ = read(&bytes[..length]);
        }
        assert!(read(&bytes).is_none());
    }
}
