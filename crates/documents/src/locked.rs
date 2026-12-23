//! Документы с паролем на открытие.

use std::sync::Arc;

use ro_encryption::{EncryptionError, Password};
use ro_pdf_format::{PdfError, PdfFile};

use crate::document::Opened;
use crate::{DocumentError, OpenDocument, OpenOptions, binary};

/// Открывает составной файл OLE: в нём лежит документ с паролем или старый
/// двоичный формат.
pub(crate) fn package(bytes: &[u8], options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    let limits = options.limits;
    let Ok(root) = ro_compound::open(bytes, &limits) else {
        return Err(DocumentError::Unsupported(binary::FAMILY));
    };
    if !ro_encryption::is_encrypted(&root) {
        return binary::read(&root, options);
    }
    let default = Password::of_excel();
    for password in [&default].into_iter().chain(&options.passwords) {
        match ro_encryption::unlock(&root, password) {
            Ok(package) => {
                // Внутри может быть только пакет: ещё один слой защиты
                // программа не раскрывает.
                if ro_compound::is_compound(&package) {
                    return Err(DocumentError::Unsupported(binary::FAMILY));
                }
                let mut document = OpenDocument::open(package, options)?;
                document.remember_password(Some(password.clone()));
                return Ok(document);
            }
            Err(EncryptionError::WrongPassword) => {}
            Err(error) => return Err(DocumentError::of(&error)),
        }
    }
    Err(refused(options))
}

pub(crate) fn pdf(bytes: &Arc<[u8]>, options: &OpenOptions) -> Result<OpenDocument, DocumentError> {
    let boxed = |opened| OpenDocument::Pdf(Opened::boxed(opened));
    match PdfFile::open(Arc::clone(bytes), options.limits) {
        Err(PdfError::Password) => {}
        other => return Ok(boxed(other?)),
    }
    for password in &options.passwords {
        match PdfFile::open_with(Arc::clone(bytes), options.limits, password.text()) {
            Err(PdfError::Password) => {}
            other => {
                let mut document = boxed(other?);
                document.remember_password(Some(password.clone()));
                return Ok(document);
            }
        }
    }
    Err(refused(options))
}

pub(crate) fn refused(options: &OpenOptions) -> DocumentError {
    DocumentError::Locked {
        is_tried: !options.passwords.is_empty(),
    }
}

impl OpenDocument {
    /// Пароль, с которым документ открыт и будет записан.
    pub fn password(&self) -> Option<&Password> {
        match self {
            Self::Writer(opened) => opened.password.as_ref(),
            Self::Sheets(opened) => opened.password.as_ref(),
            Self::Slides(opened) => opened.password.as_ref(),
            Self::Markdown(_) | Self::Latex(_) => None,
            Self::Pdf(opened) => opened.password.as_ref(),
        }
    }

    pub(crate) fn remember_password(&mut self, password: Option<Password>) {
        match self {
            Self::Writer(opened) => opened.password = password,
            Self::Sheets(opened) => opened.password = password,
            Self::Slides(opened) => opened.password = password,
            Self::Markdown(_) | Self::Latex(_) => {}
            Self::Pdf(opened) => opened.password = password,
        }
    }

    /// Можно ли зашифровать документ при записи.
    pub fn can_lock(&self) -> bool {
        matches!(self, Self::Writer(_) | Self::Sheets(_) | Self::Slides(_))
    }

    /// Ставит, меняет или снимает пароль. Действует со следующей записи.
    pub fn set_password(&mut self, password: Option<Password>) {
        if self.can_lock() && self.password() != password.as_ref() {
            self.remember_password(password);
            self.mark_unsaved();
        }
    }

    /// Содержимое файла для хранения на диске: с паролем, если он есть.
    pub fn write_private(&self) -> Result<Vec<u8>, DocumentError> {
        self.sealed(self.write()?)
    }

    /// Шифрует готовый файл паролем документа.
    pub(crate) fn sealed(&self, bytes: Vec<u8>) -> Result<Vec<u8>, DocumentError> {
        // У PDF записывается исходный зашифрованный файл.
        let Some(password) = self.password().filter(|_| self.can_lock()) else {
            return Ok(bytes);
        };
        let limits = self.limits();
        let mut random = |bytes: &mut [u8]| getrandom::fill(bytes).is_ok();
        ro_encryption::lock(&bytes, password, &limits, &mut random)
            .map_err(|error| DocumentError::verification(&error))
    }
}
