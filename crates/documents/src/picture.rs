//! Изображение из файла для вставки в документ.

use ro_pdf::Picture;

use crate::DocumentError;

/// Проверяет и распаковывает PNG или JPEG. Другие форматы отклоняются.
pub fn read_picture(bytes: Vec<u8>) -> Result<Picture, DocumentError> {
    Ok(ro_pdf_format::read_picture(bytes)?)
}

/// Размер массива пикселей до применения EXIF. При замене в DrawingML
/// ориентация рамки уже задана самим документом.
pub fn stored_pixels(picture: &Picture) -> (u32, u32) {
    if picture.orientation > 4 {
        (picture.height, picture.width)
    } else {
        (picture.width, picture.height)
    }
}
