//! Двоичные файлы Office 97–2003 в составном файле OLE.

use ro_compound::Storage;
use ro_doc::DocError;
use ro_i18n::Phrase;
use ro_ppt::PptError;
use ro_xls::XlsError;

use crate::{DocumentError, Foreign, OpenDocument, OpenOptions, Traits, foreign, locked};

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

// Признаки исходного OLE фиксируются до отбрасывания повреждённого
// VBA и до появления промежуточного DOCX, XLSX или PPTX.
fn source_traits(root: &Storage, has_macros: bool, has_active_content: bool) -> Traits {
    Traits {
        has_macros,
        has_active_content,
        is_signed: root.entries().any(|(name, _)| {
            name.trim_start_matches('\u{5}')
                .eq_ignore_ascii_case("DigitalSignature")
        }),
        ..Default::default()
    }
}

fn text(root: &Storage, options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    let read = ro_doc::read(root, &options.passwords).map_err(|error| match error {
        DocError::Locked => locked::refused(options),
        error => DocumentError::of(&error),
    })?;
    let traits = Traits {
        lost_protection: read.lost_protection,
        ..source_traits(root, read.macros.is_some(), read.has_active_content)
    };
    let parts = (read.manuscript, read.notices);
    let mut document = foreign::text(Foreign::Doc, parts, read.macros, options)?;
    document.remember_source_traits(traits);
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
    let traits = source_traits(root, read.macros.is_some(), read.has_active_content);
    let parts = (read.deck, read.notices);
    let mut document = foreign::slides(Foreign::Ppt, parts, read.macros, options)?;
    document.remember_source_traits(traits);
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
    let traits = Traits {
        lost_protection: read.lost_protection,
        ..source_traits(
            root,
            read.macros.is_some() || read.has_macro_sheet,
            read.has_active_content,
        )
    };
    let parts = (read.ledger, read.notices);
    let mut document = foreign::workbook(Foreign::Xls, parts, read.macros, options)?;
    document.remember_source_traits(traits);
    // Книга, открытая с паролем, сохраняется тоже с паролем.
    if read.password.is_some() {
        document.remember_password(read.password);
    }
    document.select_start();
    Ok(document)
}
