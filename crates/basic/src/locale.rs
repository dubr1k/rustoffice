//! Как писать числа и даты. Office берёт это из настроек системы, здесь оно
//! следует языку программы.

use ro_i18n::Language;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Locale {
    pub language: Language,
}

impl Locale {
    pub(crate) fn decimal(self) -> char {
        match self.language {
            Language::Russian => ',',
            Language::English => '.',
        }
    }

    /// Разделитель тысяч.
    pub(crate) fn group(self) -> char {
        match self.language {
            Language::Russian => '\u{a0}',
            Language::English => ',',
        }
    }

    /// Месяц стоит раньше дня.
    pub(crate) fn is_american(self) -> bool {
        self.language == Language::English
    }
}
