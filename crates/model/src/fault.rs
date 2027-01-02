use ro_i18n::Language;

/// Ошибка разбора или вычисления DAX с готовым объяснением на двух языках.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fault {
    russian: String,
    english: String,
    /// Отмена и превышение лимитов. `IFERROR` их не скрывает.
    pub is_final: bool,
}

impl Fault {
    pub fn new(russian: impl Into<String>, english: impl Into<String>) -> Self {
        Self {
            russian: russian.into(),
            english: english.into(),
            is_final: false,
        }
    }

    pub(crate) fn stop(russian: &str, english: &str) -> Self {
        Self {
            is_final: true,
            ..Self::new(russian, english)
        }
    }

    /// Добавляет, где случилась ошибка: мера, столбец или таблица.
    #[must_use]
    pub(crate) fn at(mut self, place: &str) -> Self {
        self.russian = format!("{place}: {}", self.russian);
        self.english = format!("{place}: {}", self.english);
        self
    }

    pub fn message(&self, language: Language) -> &str {
        language.pick(&self.russian, &self.english)
    }
}
