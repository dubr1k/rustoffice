use std::fmt;

/// Ключ доступа. Отладочный вывод его не показывает.
#[derive(Clone, Default, PartialEq, Eq)]
pub struct Key(String);

impl Key {
    /// Переменная среды с ключом, если его не хочется вводить в окне.
    pub const VARIABLE: &'static str = "RUSTOFFICE_AI_KEY";

    pub fn new(text: &str) -> Self {
        Self(text.trim().to_owned())
    }

    pub fn from_environment() -> Self {
        Self::new(&std::env::var(Self::VARIABLE).unwrap_or_default())
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub(crate) fn reveal(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(if self.is_empty() {
            "Key(-)"
        } else {
            "Key(…)"
        })
    }
}
