//! Двоичные файлы Office 97–2003 в составном файле OLE.

use ro_compound::Storage;
use ro_doc::DocError;
use ro_i18n::Phrase;
use ro_ppt::PptError;
use ro_xls::XlsError;

use crate::{DocumentError, Foreign, OpenDocument, OpenOptions, foreign, locked};

pub(crate) const FAMILY: Phrase = Phrase::new(
    "двоичный формат Office 97–2003",
    "binary Office 97–2003 files",
);

/// Читает файл в документ своего редактора. Вид файла виден по потокам.
pub(crate) fn read(root: &Storage, options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    if ro_xls::is_xls(root) {
        return workbook(root, options);
    }
    if ro_doc::is_doc(root) {
        return text(root, options);
    }
    if ro_ppt::is_ppt(root) {
        return slides(root, options);
    }
    Err(DocumentError::Unsupported(FAMILY))
}

fn text(root: &Storage, options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    let read = ro_doc::read(root, &options.passwords).map_err(|error| match error {
        DocError::Locked => locked::refused(options),
        error => DocumentError::of(&error),
    })?;
    let parts = (read.manuscript, read.notices);
    let mut document = foreign::text(Foreign::Doc, parts, read.macros, options)?;
    if read.password.is_some() {
        document.remember_password(read.password);
    }
    Ok(document)
}

fn slides(root: &Storage, options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    let serial = options.environment.now;
    let now = if (1.0..2958466.).contains(&serial) {
        ro_codecs::Moment(((serial - 25569.) * 86400.).floor() as i64)
    } else {
        crate::clock::now()
    };
    let read = ro_ppt::read_at(root, &options.passwords, now).map_err(|error| match error {
        PptError::Locked => locked::refused(options),
        error => DocumentError::of(&error),
    })?;
    let parts = (read.deck, read.notices);
    let mut document = foreign::slides(Foreign::Ppt, parts, read.macros, options)?;
    if read.password.is_some() {
        document.remember_password(read.password);
    }
    Ok(document)
}

fn workbook(root: &Storage, options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    let read = ro_xls::read(root, &options.passwords).map_err(|error| match error {
        XlsError::Locked => locked::refused(options),
        error => DocumentError::of(&error),
    })?;
    let parts = (read.ledger, read.notices);
    let mut document = foreign::workbook(Foreign::Xls, parts, read.macros, options)?;
    // Книга, открытая с паролем, сохраняется тоже с паролем.
    if read.password.is_some() {
        document.remember_password(read.password);
    }
    document.select_start();
    Ok(document)
}
