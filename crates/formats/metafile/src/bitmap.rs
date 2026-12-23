//! Растры DIB внутри рисунка.

use std::io::Cursor;
use std::sync::Arc;

use image::codecs::bmp::BmpDecoder;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};

use crate::drawing::Pixels;
use crate::reader::Reader;

const MAX_SIDE: u32 = 16_384;
const MAX_BYTES: u64 = 256 << 20;

/// Как точки ложатся на нарисованное раньше.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Mixing {
    Copy,
    /// Маска: белое не меняет рисунок, чёрное закрашивает.
    And,
    /// Чёрное не меняет рисунок.
    Paint,
    /// Прозрачность в самих точках, цвет уже умножен на неё.
    Alpha,
    /// Этот цвет прозрачен.
    Key([u8; 3]),
}

/// Действие по коду ROP. `None` — точки источника не нужны.
pub(crate) fn mixing(code: u32) -> Option<Mixing> {
    match code {
        0x00CC_0020 => Some(Mixing::Copy),
        0x0088_00C6 => Some(Mixing::And),
        0x00EE_0086 | 0x0066_0046 => Some(Mixing::Paint),
        0x00F0_0021 | 0x0000_0042 | 0x00FF_0062 | 0x0055_0009 | 0x005A_0049 | 0x00AA_0029 => None,
        _ => Some(Mixing::Copy),
    }
}

/// Часть растра: начало и размер. Отрицательный размер — отражение.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Source {
    pub from: [f64; 2],
    pub size: [f64; 2],
    /// Строки считаются снизу, как у `StretchDIBits`.
    pub is_from_bottom: bool,
}

/// Распаковывает заголовок с палитрой и точки.
fn decode(header: &[u8], bits: &[u8]) -> Option<image::RgbaImage> {
    let kind = Reader(header).u32(0)?;
    let compression = (kind >= 40).then(|| Reader(header).u32(16)).flatten();
    let packed = match compression {
        Some(4) => Some(ImageFormat::Jpeg),
        Some(5) => Some(ImageFormat::Png),
        _ => None,
    };
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_BYTES);
    let image = if let Some(format) = packed {
        let mut reader = ImageReader::with_format(Cursor::new(bits), format);
        reader.limits(limits);
        reader.decode().ok()?
    } else {
        let bytes = [header, bits].concat();
        let mut decoder = BmpDecoder::new_without_file_header(Cursor::new(bytes)).ok()?;
        if decoder.total_bytes() > MAX_BYTES {
            return None;
        }
        decoder.set_limits(limits).ok()?;
        DynamicImage::from_decoder(decoder).ok()?
    };
    Some(image.into_rgba8())
}

/// Прозрачность четвёртого байта точки: у простого DIB её нет, а у
/// `AlphaBlend` есть.
fn alphas(header: &[u8], bits: &[u8], image: &mut image::RgbaImage) -> Option<()> {
    let reader = Reader(header);
    if reader.u32(0)? < 40 || reader.u16(14)? != 32 || reader.u32(16)? != 0 {
        return None;
    }
    let is_top_down = reader.long(8)? < 0.0;
    let (width, height) = image.dimensions();
    let row = usize::try_from(width).ok()? * 4;
    for (y, line) in (0..height).zip(bits.chunks_exact(row)) {
        let y = if is_top_down { y } else { height - 1 - y };
        for (x, point) in (0..width).zip(line.as_chunks::<4>().0) {
            let alpha = point[3];
            let own = |part: u8| match alpha {
                0 => 0,
                alpha => (u16::from(part) * 255 / u16::from(alpha)).min(255) as u8,
            };
            let [blue, green, red, _] = *point;
            image.put_pixel(x, y, image::Rgba([own(red), own(green), own(blue), alpha]));
        }
    }
    Some(())
}

fn mix(image: &mut image::RgbaImage, mixing: Mixing, opacity: u8) {
    for point in image.pixels_mut() {
        let [red, green, blue, alpha] = point.0;
        let most = red.max(green).max(blue);
        point.0 = match mixing {
            Mixing::Copy | Mixing::Alpha => [red, green, blue, alpha],
            Mixing::And => [0, 0, 0, 255 - red.min(green).min(blue)],
            Mixing::Paint if most == 0 => [0; 4],
            Mixing::Paint => {
                let own = |part: u8| (u16::from(part) * 255 / u16::from(most)) as u8;
                [own(red), own(green), own(blue), most]
            }
            Mixing::Key(key) if key == [red, green, blue] => [0; 4],
            Mixing::Key(_) => [red, green, blue, 255],
        };
        point.0[3] = (u16::from(point.0[3]) * u16::from(opacity) / 255) as u8;
    }
}

/// Готовый растр нужной части. Второе значение — отражения по осям.
pub(crate) fn read(
    header: &[u8],
    bits: &[u8],
    source: Option<Source>,
    mixing: Mixing,
    opacity: u8,
) -> Option<(Arc<Pixels>, [bool; 2])> {
    let mut image = decode(header, bits)?;
    if mixing == Mixing::Alpha {
        // Без прозрачности в точках растр остаётся непрозрачным.
        let _ = alphas(header, bits, &mut image);
    }
    let (width, height) = image.dimensions();
    let mut flips = [false; 2];
    if let Some(source) = source {
        let span = |axis: usize, whole: u32| -> Option<(u32, u32)> {
            let whole = f64::from(whole);
            let (from, size) = (source.from[axis], source.size[axis]);
            let (low, high) = (from.min(from + size), from.max(from + size));
            let (low, high) = match axis == 1 && source.is_from_bottom {
                true => (whole - high, whole - low),
                false => (low, high),
            };
            let (low, high) = (low.clamp(0.0, whole), high.clamp(0.0, whole));
            (high - low >= 1.0).then_some((low as u32, (high - low) as u32))
        };
        flips = source.size.map(|size| size < 0.0);
        let ((x, wide), (y, high)) = (span(0, width)?, span(1, height)?);
        if (wide, high) != (width, height) {
            image = image::imageops::crop_imm(&image, x, y, wide, high).to_image();
        }
    }
    mix(&mut image, mixing, opacity);
    let (width, height) = image.dimensions();
    let pixels = Pixels {
        width,
        height,
        rgba: image.into_raw(),
    };
    (width > 0 && height > 0).then(|| (Arc::new(pixels), flips))
}

/// Средний цвет узора кисти.
pub(crate) fn average(header: &[u8], bits: &[u8]) -> Option<[u8; 3]> {
    let image = decode(header, bits)?;
    let count = u64::from(image.width()) * u64::from(image.height());
    let mut sums = [0_u64; 3];
    for point in image.pixels() {
        for (sum, part) in sums.iter_mut().zip(point.0) {
            *sum += u64::from(part);
        }
    }
    (count > 0).then(|| sums.map(|sum| (sum / count) as u8))
}

/// Делит растр WMF на заголовок с палитрой и точки.
pub(crate) fn split(bytes: &[u8]) -> Option<(&[u8], &[u8])> {
    let reader = Reader(bytes);
    let size = reader.index(0)?;
    let table = if size == 12 {
        match reader.u16(10)? {
            depth @ 1..=8 => 3 << depth,
            _ => 0,
        }
    } else {
        let (depth, compression) = (reader.u16(14)?, reader.u32(16)?);
        let used = reader.index(32)?;
        let masks = if compression == 3 && size == 40 {
            12
        } else {
            0
        };
        let colors = match (used, depth) {
            (0, 1..=8) => 1 << depth,
            (used, _) => used.min(256),
        };
        masks + colors * 4
    };
    bytes.split_at_checked(size.checked_add(table)?)
}
