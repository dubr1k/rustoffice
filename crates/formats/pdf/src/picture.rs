//! Проверка изображения до вставки на страницу.

use std::io::Cursor;

use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits};
use ro_i18n::Phrase;
use ro_pdf::Picture;

use crate::PdfError;

/// Предел стороны. Фото с камеры помещается, а бомба в 60 000 точек — нет.
pub(crate) const MAX_SIDE: u32 = 16_384;
pub(crate) const MAX_BYTES: u64 = 256 << 20;

/// Распаковывает изображение целиком: повреждённый файл не должен попасть на
/// страницу пустым прямоугольником.
pub fn read_picture(bytes: Vec<u8>) -> Result<Picture, PdfError> {
    let (_, orientation, image) = decode(&bytes)?;
    if format(&bytes) == Some(ImageFormat::Jpeg) && Jpeg::read(&bytes).is_none() {
        return Err(damaged());
    }
    let (mut width, mut height) = (image.width(), image.height());
    // Значения с пятого по восьмое меняют стороны местами.
    if orientation > 4 {
        std::mem::swap(&mut width, &mut height);
    }
    Ok(Picture {
        data: bytes.into(),
        width,
        height,
        orientation,
    })
}

fn damaged() -> PdfError {
    PdfError::Picture(Phrase::new(
        "изображение повреждено или слишком велико",
        "the image is damaged or too large",
    ))
}

fn format(bytes: &[u8]) -> Option<ImageFormat> {
    let format = image::guess_format(bytes).ok()?;
    matches!(format, ImageFormat::Png | ImageFormat::Jpeg).then_some(format)
}

/// Формат, поворот из EXIF и точки без этого поворота.
pub(crate) fn decode(bytes: &[u8]) -> Result<(ImageFormat, u8, DynamicImage), PdfError> {
    let format = format(bytes).ok_or(PdfError::Picture(Phrase::new(
        "поддерживаются только изображения PNG и JPEG",
        "only PNG and JPEG images are supported",
    )))?;
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(MAX_BYTES);
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| damaged())?;
    if decoder.total_bytes() > MAX_BYTES {
        return Err(damaged());
    }
    let orientation = decoder.orientation().map_or(1, |turn| turn.to_exif());
    let image = DynamicImage::from_decoder(decoder).map_err(|_| damaged())?;
    Ok((format, orientation, image))
}

/// JPEG, который можно положить в PDF без перекодирования.
pub(crate) struct Jpeg {
    pub components: u8,
    /// Тот же поток без EXIF, XMP и IPTC: в них бывают место съёмки и имя
    /// владельца, а для рисования они не нужны.
    pub data: Vec<u8>,
}

impl Jpeg {
    /// `None`, если поток оборван или устроен непонятно.
    pub fn read(bytes: &[u8]) -> Option<Self> {
        const START_OF_SCAN: u8 = 0xDA;
        let mut data = bytes.get(..2)?.to_vec();
        let mut components = None;
        let mut at = 2;
        loop {
            let [0xFF, marker] = *bytes.get(at..at + 2)? else {
                return None;
            };
            // Перед маркером допустимы заполняющие байты.
            if marker == 0xFF {
                at += 1;
                continue;
            }
            let size = bytes.get(at + 2..at + 4)?;
            let end = at + 2 + usize::from(u16::from_be_bytes([size[0], size[1]]));
            let segment = bytes.get(at..end)?;
            match marker {
                0xE1 | 0xED => {}
                START_OF_SCAN => break,
                // Начало кадра. C4, C8 и CC заняты другими таблицами.
                0xC0..=0xCF if !matches!(marker, 0xC4 | 0xC8 | 0xCC) => {
                    components = segment.get(9).copied();
                    data.extend_from_slice(segment);
                }
                _ => data.extend_from_slice(segment),
            }
            at = end;
        }
        let tail = &bytes[at..];
        let end = tail.windows(2).rposition(|pair| pair == [0xFF, 0xD9])?;
        data.extend_from_slice(&tail[..end + 2]);
        Some(Self {
            components: components?,
            data,
        })
    }
}
