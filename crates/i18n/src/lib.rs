//! Языки приложения.
//!
//! Обе формулировки записываются рядом, в месте использования. Пропустить
//! перевод нельзя: макрос [`tr!`] и тип [`Phrase`] требуют оба текста, поэтому
//! неполная локализация не собирается. Язык передаётся явно, глобального
//! состояния нет: один процесс может отвечать разным клиентам на разных языках.

mod received;

use std::fmt;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Language {
    #[default]
    Russian,
    English,
}

impl Language {
    pub const ALL: [Language; 2] = [Self::Russian, Self::English];

    /// Разбирает метку вида `ru`, `ru-RU`, `en_US.UTF-8`.
    pub fn from_tag(tag: &str) -> Option<Self> {
        let primary = tag
            .split(['-', '_', '.', '@'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase();
        match primary.as_str() {
            "ru" | "rus" | "russian" => Some(Self::Russian),
            "en" | "eng" | "english" => Some(Self::English),
            _ => None,
        }
    }

    /// Выбирает язык по переменным среды в порядке их важности в POSIX.
    /// Для прочих языков системы используется английский.
    pub fn from_environment(read: impl Fn(&str) -> Option<String>) -> Self {
        ["RUSTOFFICE_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
            .into_iter()
            .filter_map(read)
            .find(|value| !value.is_empty())
            .and_then(|value| Self::from_tag(&value))
            .unwrap_or(Self::English)
    }

    pub fn tag(self) -> &'static str {
        match self {
            Self::Russian => "ru",
            Self::English => "en",
        }
    }

    /// Название языка на нём самом.
    pub fn native_name(self) -> &'static str {
        match self {
            Self::Russian => "Русский",
            Self::English => "English",
        }
    }

    pub fn pick<T>(self, russian: T, english: T) -> T {
        match self {
            Self::Russian => russian,
            Self::English => english,
        }
    }
}

/// Постоянный текст на двух языках.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Phrase {
    pub russian: &'static str,
    pub english: &'static str,
}

impl Phrase {
    pub const fn new(russian: &'static str, english: &'static str) -> Self {
        Self { russian, english }
    }

    pub fn get(self, language: Language) -> &'static str {
        language.pick(self.russian, self.english)
    }
}

/// Сообщение, которое умеет выразить себя на любом языке приложения.
pub trait Localize {
    fn localize(&self, language: Language) -> String;
}

impl Localize for Phrase {
    fn localize(&self, language: Language) -> String {
        self.get(language).to_owned()
    }
}

/// Форматирует текст на выбранном языке: `tr!(language, "файл {name}", "file {name}")`.
#[macro_export]
macro_rules! tr {
    ($language:expr, $russian:literal, $english:literal $(, $($argument:tt)*)?) => {
        match $language {
            $crate::Language::Russian => ::std::format!($russian $(, $($argument)*)?),
            $crate::Language::English => ::std::format!($english $(, $($argument)*)?),
        }
    };
}

/// Реализует `Display` и `Error` через [`Localize`]. Язык журналов и
/// `to_string()` — английский, для пользователя вызывается `localize`.
#[macro_export]
macro_rules! localized_error {
    ($name:ty) => {
        impl ::std::fmt::Display for $name {
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.write_str(&$crate::Localize::localize(self, $crate::Language::English))
            }
        }

        impl ::std::error::Error for $name {}
    };
}

/// Выбирает форму слова для числа: «1 файл», «2 файла», «5 файлов».
pub fn plural(
    language: Language,
    count: u64,
    russian: [&'static str; 3],
    english: [&'static str; 2],
) -> &'static str {
    match language {
        Language::English => english[usize::from(count != 1)],
        Language::Russian => {
            let (tens, ones) = (count % 100, count % 10);
            russian[match ones {
                _ if (11..=14).contains(&tens) => 2,
                1 => 0,
                2..=4 => 1,
                _ => 2,
            }]
        }
    }
}

impl fmt::Display for Language {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.tag())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_language() {
        assert_eq!(Language::from_tag("ru_RU.UTF-8"), Some(Language::Russian));
        assert_eq!(Language::from_tag("en-GB"), Some(Language::English));
        assert_eq!(Language::from_tag("de"), None);
        let read = |name: &str| (name == "LANG").then(|| "ru_RU.UTF-8".to_owned());
        assert_eq!(Language::from_environment(read), Language::Russian);
        assert_eq!(Language::from_environment(|_| None), Language::English);
    }

    #[test]
    fn formats_on_both_languages() {
        let name = "Отчёт";
        assert_eq!(
            tr!(Language::Russian, "файл {name}", "file {name}"),
            "файл Отчёт"
        );
        assert_eq!(
            tr!(Language::English, "файл {}", "file {}", name),
            "file Отчёт"
        );
    }

    #[test]
    fn chooses_plural_form() {
        let word = |count| {
            plural(
                Language::Russian,
                count,
                ["файл", "файла", "файлов"],
                ["", ""],
            )
        };
        assert_eq!(
            [1, 2, 5, 11, 21, 112, 124].map(word),
            [
                "файл",
                "файла",
                "файлов",
                "файлов",
                "файл",
                "файлов",
                "файла"
            ]
        );
        assert_eq!(
            plural(Language::English, 1, ["", "", ""], ["file", "files"]),
            "file"
        );
    }
}
