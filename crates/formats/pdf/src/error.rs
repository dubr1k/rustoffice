use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

use crate::content::Obstacle;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PdfError {
    Codec(CodecError),
    /// Файл защищён паролем, без него содержимое недоступно.
    Password,
    /// Правку нельзя записать, не потеряв данные.
    Unsupported(Phrase),
    /// Изображение нельзя вставить.
    Picture(Phrase),
    /// Строка или изображение страницы не меняется.
    Content {
        what: String,
        obstacle: Obstacle,
    },
    /// Записанный файл прочитался иначе, чем ожидалось. Копия не создаётся.
    Verification {
        page: usize,
    },
    /// Закладки прочитались иначе.
    Bookmarks,
    /// Поля формы прочитались иначе.
    Fields,
    /// Сведения о файле прочитались иначе.
    Properties,
}

impl PdfError {
    pub(crate) fn malformed(detail: &str) -> Self {
        Self::Codec(CodecError::malformed("PDF", detail))
    }
}

impl From<CodecError> for PdfError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl Localize for PdfError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Codec(error) => error.localize(language),
            Self::Password => tr!(
                language,
                "файл защищён паролем",
                "the file is password-protected"
            ),
            Self::Unsupported(what) => {
                let what = what.get(language);
                tr!(
                    language,
                    "запись пока не поддерживает: {what}",
                    "saving does not support this yet: {what}"
                )
            }
            Self::Picture(reason) => reason.localize(language),
            Self::Content { what, obstacle } => {
                let obstacle = obstacle.localize(language);
                tr!(
                    language,
                    "содержимое страницы не меняется, «{what}»: {obstacle}",
                    "the page content cannot be changed, “{what}”: {obstacle}"
                )
            }
            Self::Verification { page } => {
                let page = page + 1;
                tr!(
                    language,
                    "проверка записи не прошла: страница {page} прочиталась иначе",
                    "write verification failed: page {page} was read back differently"
                )
            }
            Self::Bookmarks => tr!(
                language,
                "проверка записи не прошла: закладки прочитались иначе",
                "write verification failed: the bookmarks were read back differently"
            ),
            Self::Properties => tr!(
                language,
                "проверка записи не прошла: свойства документа прочитались иначе",
                "write verification failed: the document properties were read back differently"
            ),
            Self::Fields => tr!(
                language,
                "проверка записи не прошла: поля формы прочитались иначе",
                "write verification failed: the form fields were read back differently"
            ),
        }
    }
}

localized_error!(PdfError);
