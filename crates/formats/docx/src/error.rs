use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};
use ro_opc::OpcError;

#[derive(Debug)]
pub enum DocxError {
    Package(OpcError),
    /// Главная часть пакета не является документом Word.
    NotDocument(String),
    /// Правку нельзя записать, не потеряв данные.
    Unsupported(Phrase),
    /// Записанный файл прочитался иначе, чем ожидалось. Копия не создаётся.
    Verification {
        paragraph: usize,
    },
}

impl From<OpcError> for DocxError {
    fn from(error: OpcError) -> Self {
        Self::Package(error)
    }
}

impl From<CodecError> for DocxError {
    fn from(error: CodecError) -> Self {
        Self::Package(error.into())
    }
}

impl Localize for DocxError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Package(error) => error.localize(language),
            Self::NotDocument(kind) => tr!(
                language,
                "это не документ Word: {kind}",
                "this is not a Word document: {kind}"
            ),
            Self::Unsupported(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "запись пока не поддерживает: {what}",
                    "saving does not support this yet: {what}"
                )
            }
            Self::Verification { paragraph } => {
                let paragraph = paragraph + 1;
                tr!(
                    language,
                    "проверка записи не прошла: абзац {paragraph} прочитался иначе",
                    "write verification failed: paragraph {paragraph} was read back differently"
                )
            }
        }
    }
}

localized_error!(DocxError);
