//! Страницы другого файла PDF для вставки в документ.

use ro_codecs::Limits;
use ro_pdf::Import;
use ro_pdf_format::PdfFile;

use crate::DocumentError;

/// Читает файл целиком: каждая вставленная страница ссылается на его объекты.
/// Защищённый паролем файл отклоняется.
pub fn read_pages(bytes: Vec<u8>, limits: Limits) -> Result<Import, DocumentError> {
    let (file, document) = PdfFile::open(bytes, limits)?;
    Ok(file.into_import(document)?)
}
