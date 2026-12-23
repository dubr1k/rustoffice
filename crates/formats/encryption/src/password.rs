use std::fmt;
use std::sync::Arc;

/// Пароль документа. В отладочный вывод не попадает.
#[derive(Clone, PartialEq, Eq)]
pub struct Password(Arc<str>);

impl Password {
    /// Длиннее Office пароль не принимает.
    pub const MAX: usize = 255;

    pub fn new(text: &str) -> Self {
        Self(text.into())
    }

    /// Этим паролем Excel шифрует книги, которые открываются без вопроса.
    pub fn of_excel() -> Self {
        Self::new("VelvetSweatshop")
    }

    pub fn text(&self) -> &str {
        &self.0
    }

    pub(crate) fn utf16(&self) -> Vec<u8> {
        let units = self.0.encode_utf16();
        units.flat_map(u16::to_le_bytes).collect()
    }
}

impl fmt::Debug for Password {
    fn fmt(&self, output: &mut fmt::Formatter<'_>) -> fmt::Result {
        output.write_str("Password(…)")
    }
}
