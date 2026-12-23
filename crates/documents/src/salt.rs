//! Случайная соль для пароля ограничения правки.

use ro_i18n::Phrase;
use ro_writer::{Lock, Owner};

use crate::DocumentError;

/// Хеш нового пароля. Пустой пароль значит, что ограничение снимет любой.
pub fn lock(owner: Owner, password: &str) -> Result<Option<Lock>, DocumentError> {
    if password.is_empty() {
        return Ok(None);
    }
    let mut salt = [0; 16];
    getrandom::fill(&mut salt).map_err(|_| {
        DocumentError::Unsupported(Phrase::new(
            "пароль: система не выдала случайные числа",
            "a password: the system gave no random numbers",
        ))
    })?;
    Ok(Some(Lock::new(owner, password, &salt)))
}
