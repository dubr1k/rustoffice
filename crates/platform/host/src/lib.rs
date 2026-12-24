//! Сведения о компьютере и пользователе, которых нет в стандартной библиотеке.

mod folders;
pub mod harness;
mod link;

use std::env;

use jiff::ZonedDateTime;
use ro_i18n::Language;

pub use folders::state_folder;
pub use link::{is_safe, open_link, open_media};

/// Язык интерфейса: выбор в `RUSTOFFICE_LANG`, затем переменные среды и
/// настройки системы. Для прочих языков используется английский.
pub fn language() -> Language {
    let listed = ["RUSTOFFICE_LANG", "LC_ALL", "LC_MESSAGES", "LANG"]
        .into_iter()
        .filter_map(|name| env::var(name).ok())
        // Значение «C» означает отсутствие настройки, а не английский язык.
        .find(|value| !matches!(value.as_str(), "" | "C" | "POSIX" | "C.UTF-8"));
    listed
        .or_else(sys_locale::get_locale)
        .and_then(|tag| Language::from_tag(&tag))
        .unwrap_or(Language::English)
}

/// Сдвиг местного времени от UTC в минутах. Нужен функциям СЕГОДНЯ и ТДАТА.
pub fn utc_offset_minutes() -> i32 {
    ZonedDateTime::now().offset().seconds() / 60
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn offset_is_a_real_time_zone() {
        assert!((-12 * 60..=14 * 60).contains(&utc_offset_minutes()));
    }

    #[test]
    fn state_folder_belongs_to_the_program() {
        if let Some(folder) = state_folder() {
            assert!(folder.is_absolute());
            let name = folder.file_name().unwrap_or_default().to_ascii_lowercase();
            assert_eq!(name, "rustoffice");
        }
    }
}
