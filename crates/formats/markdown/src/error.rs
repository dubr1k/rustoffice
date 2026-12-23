use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, localized_error, tr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MarkdownError {
    Codec(CodecError),
    /// Байты не соответствуют кодировке. Угадывание исказило бы текст.
    Encoding {
        name: &'static str,
        offset: usize,
    },
    /// В файле есть нулевые символы: это не текст.
    Binary,
    /// Записанный текст прочитался иначе.
    Verification,
}

impl Localize for MarkdownError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Codec(error) => error.localize(language),
            Self::Encoding { name, offset } => tr!(
                language,
                "файл не соответствует кодировке {name}, первый неверный байт {offset}. Сохраните его в UTF-8",
                "the file is not valid {name}, the first invalid byte is {offset}. Save it as UTF-8"
            ),
            Self::Binary => tr!(
                language,
                "это двоичный файл, а не текст",
                "this is a binary file, not text"
            ),
            Self::Verification => tr!(
                language,
                "проверка записи не прошла: текст прочитался иначе",
                "write verification failed: the text was read back differently"
            ),
        }
    }
}

localized_error!(MarkdownError);
