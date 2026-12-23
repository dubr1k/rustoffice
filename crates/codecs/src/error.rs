use std::fmt;

use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

/// Ошибка чтения входных данных. Каждый вариант несёт место или предел,
/// чтобы пользователь видел причину отказа.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CodecError {
    /// Превышен предел разбора.
    Limit { what: Phrase, limit: u64 },
    /// Данные повреждены.
    Malformed { place: String, detail: String },
    /// Данные корректны, но такая возможность не поддерживается.
    Unsupported { what: Phrase, place: String },
}

impl CodecError {
    /// `detail` — техническая причина, обычно сообщение парсера на английском.
    pub fn malformed(place: impl Into<String>, detail: impl fmt::Display) -> Self {
        Self::Malformed {
            place: place.into(),
            detail: detail.to_string(),
        }
    }

    pub fn unsupported(what: Phrase, place: impl Into<String>) -> Self {
        Self::Unsupported {
            what,
            place: place.into(),
        }
    }
}

impl Localize for CodecError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Limit { what, limit } => {
                let what = what.get(language);
                tr!(
                    language,
                    "превышен предел «{what}» ({limit})",
                    "limit exceeded: {what} ({limit})"
                )
            }
            Self::Malformed { place, detail } => tr!(
                language,
                "повреждены данные в {place}: {detail}",
                "damaged data in {place}: {detail}"
            ),
            Self::Unsupported { what, place } => {
                let what = what.get(language);
                tr!(
                    language,
                    "не поддерживается: {what} ({place})",
                    "not supported: {what} ({place})"
                )
            }
        }
    }
}

localized_error!(CodecError);
