//! Начало совместной работы: одинаковый документ у всех.
//!
//! Номера абзацев и фигур, которые помнит открытый документ, в файл не
//! попадают. Поэтому и ведущий, и участники читают один и тот же записанный
//! файл в одних и тех же условиях и получают одни и те же номера.

use ro_calc::TextPlatform;
use ro_i18n::{Language, Phrase};
use serde::{Deserialize, Serialize};

use super::parcel::{pack, unpack};
use crate::{DocumentError, OpenDocument, OpenOptions};

#[derive(Serialize, Deserialize)]
struct Written {
    extension: String,
    file: Vec<u8>,
    /// Условия пересчёта формул.
    now: f64,
    seed: u64,
    is_russian: bool,
    is_mac: bool,
}

const DAMAGED: Phrase = Phrase::new(
    "совместная работа: документ ведущего не разобран",
    "co-editing: the host document could not be read",
);

impl OpenDocument {
    /// Записывает документ для участников и читает его так же, как прочитают
    /// они. Возвращает посылку и документ, в котором ведущий продолжит
    /// работу. Шаги отмены в нём начинаются заново.
    pub fn share(&self, options: &OpenOptions) -> Result<(Vec<u8>, Self), DocumentError> {
        // Файл PDF с паролем записывается зашифрованным, участник его не
        // откроет, а пароль без спроса не передаётся.
        if matches!(self, Self::Pdf(_)) && self.password().is_some() {
            return Err(DocumentError::Unsupported(Phrase::new(
                "совместная работа с PDF, закрытым паролем",
                "co-editing a password-protected PDF",
            )));
        }
        let environment = match self {
            Self::Sheets(opened) => &opened.session.model().book.environment,
            _ => &options.environment,
        };
        let written = Written {
            extension: self.kind().extensions()[0].to_owned(),
            file: self.write()?,
            now: environment.now,
            seed: environment.seed,
            is_russian: environment.language == Language::Russian,
            is_mac: environment.platform == TextPlatform::Mac,
        };
        let start = pack(&written).ok_or(DocumentError::Unsupported(DAMAGED))?;
        let mut document = Self::read_shared(&start)?;
        document.remember_password(self.password().cloned());
        if let Some(origin) = self.origin() {
            document.set_origin(origin.clone());
        }
        if self.is_dirty() {
            document.mark_unsaved();
        }
        Ok((start, document))
    }

    /// Читает документ, который прислал ведущий.
    pub fn read_shared(start: &[u8]) -> Result<Self, DocumentError> {
        let written: Option<Written> = unpack(start);
        let written = written.ok_or(DocumentError::Unsupported(DAMAGED))?;
        let mut options = OpenOptions::default();
        options.environment.now = written.now;
        options.environment.seed = written.seed;
        options.environment.language = match written.is_russian {
            true => Language::Russian,
            false => Language::English,
        };
        options.environment.platform = match written.is_mac {
            true => TextPlatform::Mac,
            false => TextPlatform::Windows,
        };
        Self::open_own(written.file, &written.extension, &options)
    }
}
