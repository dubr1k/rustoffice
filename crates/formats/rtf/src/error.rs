use ro_i18n::{Language, Localize};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RtfError {
    NotRtf,
    /// Скобки вложены глубже, чем бывает в настоящих документах.
    TooDeep,
    /// Записанный файл читается не так, как исходный документ.
    Unverified,
}

impl Localize for RtfError {
    fn localize(&self, language: Language) -> String {
        let text = match self {
            Self::NotRtf => language.pick("это не документ RTF", "this is not an RTF document"),
            Self::TooDeep => language.pick(
                "файл RTF повреждён: слишком глубокая вложенность",
                "the RTF file is damaged: nesting is too deep",
            ),
            Self::Unverified => language.pick(
                "проверка RTF не прошла, файл не записан",
                "the RTF check failed, the file was not written",
            ),
        };
        text.to_owned()
    }
}
