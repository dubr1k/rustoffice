use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, localized_error};
use ro_opc::OpcError;

#[derive(Debug)]
pub enum OdfError {
    /// Архив или XML повреждён.
    Package(OpcError),
    NotOdf,
    /// Части файла зашифрованы паролем OpenDocument.
    Locked,
    /// Недоступен точный перенос защиты структуры или отдельных листов.
    TableProtection,
    /// Повторы ячеек или строк дают больше, чем программа готова прочитать.
    TooLarge,
    /// Записанный файл читается не так, как исходный документ.
    Unverified,
}

impl Localize for OdfError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::Package(error) => return error.localize(language),
            Self::NotOdf => language.pick(
                "это не документ OpenDocument",
                "this is not an OpenDocument file",
            ),
            Self::Locked => language.pick(
                "документ OpenDocument защищён паролем, такие файлы пока не читаются",
                "the OpenDocument file is password protected, such files cannot be read yet",
            ),
            Self::TableProtection => language.pick(
                "невозможно перенести пароль или ограничения правки таблицы без изменения защиты",
                "the spreadsheet password or editing restrictions cannot be transferred without changing the protection",
            ),
            Self::TooLarge => language.pick(
                "в документе слишком много ячеек",
                "the document has too many cells",
            ),
            Self::Unverified => language.pick(
                "проверка OpenDocument не прошла, файл не записан",
                "the OpenDocument check failed, the file was not written",
            ),
        };
        text.to_owned()
    }
}

localized_error!(OdfError);

impl From<OpcError> for OdfError {
    fn from(error: OpcError) -> Self {
        Self::Package(error)
    }
}

impl From<CodecError> for OdfError {
    fn from(error: CodecError) -> Self {
        Self::Package(error.into())
    }
}
