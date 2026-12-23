use ro_encryption::EncryptionError;
use ro_i18n::{Language, Localize};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DocError {
    Damaged,
    /// Документ Word 95 или старше.
    Old,
    /// Документ открывается только с паролем.
    Locked,
    /// Способ защиты программа не знает.
    Encryption(EncryptionError),
    /// Документ не помещается в двоичный файл.
    TooLarge,
    /// Записанный документ прочитался иначе.
    Unverified,
    /// Проект VBA не записался.
    Macros,
}

impl Localize for DocError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::Damaged => language.pick(
                "документ Word 97–2003 повреждён",
                "the Word 97–2003 document is damaged",
            ),
            Self::Old => language.pick(
                "документ сохранён в Word 95 или старше, такие версии не поддержаны",
                "the document was saved by Word 95 or earlier, those versions are not supported",
            ),
            Self::Locked => language.pick(
                "документ защищён паролем",
                "the document is protected with a password",
            ),
            Self::TooLarge => language.pick(
                "документ слишком велик для Word 97–2003",
                "the document is too large for Word 97–2003",
            ),
            Self::Macros => language.pick(
                "проект VBA не записался, файл не сохранён",
                "the VBA project was not written, the file was not saved",
            ),
            Self::Unverified => language.pick(
                "записанный документ прочитался иначе, файл не сохранён",
                "the written document read back differently, the file was not saved",
            ),
            Self::Encryption(error) => return error.localize(language),
        };
        text.to_owned()
    }
}

impl std::fmt::Display for DocError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.localize(Language::English))
    }
}

impl std::error::Error for DocError {}
