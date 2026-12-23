//! Пароли документов. Их называет человек при запуске: в запросы и ответы
//! агента они не попадают.

use std::path::Path;

use ro_commands::ErrorCode;
use ro_documents::Password;
use ro_i18n::tr;
use ro_storage::read;

use crate::Failure;

const MAX_BYTES: u64 = 64 << 10;
/// Каждый пароль проверяется долгим расчётом, поэтому список короткий.
const MAX_COUNT: usize = 32;

/// Читает файл: по одному паролю в строке.
pub fn read_passwords(path: &Path) -> Result<Vec<Password>, Failure> {
    let bytes = read(path, MAX_BYTES)?;
    let text = String::from_utf8(bytes).map_err(|_| {
        Failure::invalid(
            "файл паролей должен быть в UTF-8",
            "the password file must be UTF-8",
        )
    })?;
    // Пробелы по краям могут быть частью пароля.
    let lines = text.trim_start_matches('\u{FEFF}').lines();
    let passwords: Vec<Password> = lines
        .filter(|line| !line.is_empty())
        .map(Password::new)
        .collect();
    if passwords.len() > MAX_COUNT {
        return Err(Failure::with(ErrorCode::InvalidRequest, |language| {
            tr!(
                language,
                "в файле паролей больше {MAX_COUNT} строк",
                "the password file has more than {MAX_COUNT} lines"
            )
        }));
    }
    Ok(passwords)
}
