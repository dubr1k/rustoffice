use ro_calc::BookError;
use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};
use ro_opc::OpcError;

#[derive(Debug)]
pub enum XlsxError {
    Package(OpcError),
    Book(BookError),
    /// Главная часть пакета не является книгой Excel.
    NotWorkbook(String),
    /// Правку нельзя записать, не потеряв данные.
    Unsupported(Phrase),
    /// Записанный файл прочитался иначе, чем ожидалось. Копия не создаётся.
    Verification {
        address: String,
    },
}

impl From<OpcError> for XlsxError {
    fn from(error: OpcError) -> Self {
        Self::Package(error)
    }
}

impl From<CodecError> for XlsxError {
    fn from(error: CodecError) -> Self {
        Self::Package(error.into())
    }
}

impl From<BookError> for XlsxError {
    fn from(error: BookError) -> Self {
        Self::Book(error)
    }
}

impl Localize for XlsxError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Package(error) => error.localize(language),
            Self::Book(error) => error.localize(language),
            Self::NotWorkbook(kind) => tr!(
                language,
                "это не книга Excel: {kind}",
                "this is not an Excel workbook: {kind}"
            ),
            Self::Unsupported(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "запись пока не поддерживает: {what}",
                    "saving does not support this yet: {what}"
                )
            }
            Self::Verification { address } => tr!(
                language,
                "проверка записи не прошла: {address} прочиталось иначе",
                "write verification failed: {address} was read back differently"
            ),
        }
    }
}

localized_error!(XlsxError);
