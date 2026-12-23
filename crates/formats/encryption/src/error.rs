use ro_codecs::CodecError;
use ro_i18n::{Language, Localize, localized_error, tr};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EncryptionError {
    Codec(CodecError),
    WrongPassword,
    /// Способ шифрования, который программа не знает.
    Method(String),
    /// Содержимое не сходится с контрольной суммой.
    Changed,
    /// Система не выдала случайных чисел.
    NoRandom,
    /// Записанный файл расшифровался иначе.
    Unverified,
}

impl From<CodecError> for EncryptionError {
    fn from(error: CodecError) -> Self {
        Self::Codec(error)
    }
}

impl Localize for EncryptionError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::Codec(error) => return error.localize(language),
            Self::Method(method) => {
                return tr!(
                    language,
                    "документ зашифрован способом, который программа не читает ({method})",
                    "the document is encrypted with a method the program cannot read ({method})"
                );
            }
            Self::WrongPassword => language.pick("пароль не подошёл", "the password is wrong"),
            Self::Changed => language.pick(
                "зашифрованный документ повреждён: содержимое не сходится с контрольной суммой",
                "the encrypted document is damaged: its content does not match the checksum",
            ),
            Self::NoRandom => language.pick(
                "зашифровать нельзя: система не выдала случайные числа",
                "cannot encrypt: the system gave no random numbers",
            ),
            Self::Unverified => language.pick(
                "проверка зашифрованного файла не прошла, он не записан",
                "the check of the encrypted file failed, it was not written",
            ),
        };
        text.to_owned()
    }
}

localized_error!(EncryptionError);
