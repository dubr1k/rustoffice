use ro_i18n::{Language, Localize, localized_error, tr};

/// Почему звук не записан или файл не проигран.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MediaError {
    /// В системе нет программы или службы записи.
    NoService,
    /// Система только что спросила пользователя о микрофоне.
    Asked,
    /// Доступ к микрофону запрещён в настройках системы.
    Denied,
    /// Система не проигрывает такие файлы.
    Unsupported,
    /// Система отказала. Её пояснение может быть пустым.
    Refused(String),
}

impl Localize for MediaError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::NoService => tr!(
                language,
                "запись звука недоступна: в системе нет программы parec или arecord",
                "sound recording is not available: neither parec nor arecord was found"
            ),
            Self::Asked => tr!(
                language,
                "разрешите доступ к микрофону в окне системы и начните запись снова",
                "allow access to the microphone in the system prompt, then start recording again"
            ),
            Self::Denied => tr!(
                language,
                "доступ к микрофону запрещён в настройках системы",
                "access to the microphone is denied in the system settings"
            ),
            Self::Unsupported => tr!(
                language,
                "система не умеет проигрывать этот файл внутри слайда",
                "the system cannot play this file inside a slide"
            ),
            Self::Refused(reason) if reason.is_empty() => tr!(
                language,
                "система отказала без объяснения",
                "the system refused without a reason"
            ),
            Self::Refused(reason) => tr!(
                language,
                "система отказала: {reason}",
                "the system refused: {reason}"
            ),
        }
    }
}

localized_error!(MediaError);
