//! Изображение из файла для вставки в документ.

use ro_pdf::Picture;

use crate::DocumentError;

/// Проверяет и распаковывает PNG или JPEG. Другие форматы отклоняются.
pub fn read_picture(bytes: Vec<u8>) -> Result<Picture, DocumentError> {
    Ok(ro_pdf_format::read_picture(bytes)?)
}
