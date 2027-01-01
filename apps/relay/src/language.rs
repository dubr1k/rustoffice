//! Небольшой словарь отдельной серверной утилиты без зависимостей редакторов.
use std::io;

use crate::service::State;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Language {
    Ru,
    En,
}

impl Language {
    pub fn select(preference: Option<&str>) -> io::Result<Self> {
        match preference {
            Some("ru") => Ok(Self::Ru),
            Some("en") => Ok(Self::En),
            Some(_) => Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "expected --lang ru or --lang en",
            )),
            None => {
                let locale = ["LC_ALL", "LC_MESSAGES", "LANG"]
                    .into_iter()
                    .filter_map(|name| std::env::var(name).ok())
                    .find(|s| !s.is_empty())
                    .unwrap_or_default();
                Ok(if locale.starts_with("en") {
                    Self::En
                } else {
                    Self::Ru
                })
            }
        }
    }

    pub fn pick(self, ru: &'static str, en: &'static str) -> &'static str {
        match self {
            Self::Ru => ru,
            Self::En => en,
        }
    }

    pub fn toggle(&mut self) {
        *self = if *self == Self::Ru {
            Self::En
        } else {
            Self::Ru
        };
    }

    pub fn state(self, state: State) -> &'static str {
        match state {
            State::Starting => self.pick("Запуск", "Starting"),
            State::Restarting => self.pick("Автоперезапуск после сбоя", "Restarting after failure"),
            State::Stopping => self.pick("Остановка", "Stopping"),
            State::Running => self.pick("Запущена", "Running"),
            State::Stopped => self.pick("Остановлена", "Stopped"),
            State::Failed => self.pick("Сбой службы", "Service failed"),
            State::Missing => self.pick("Служба не установлена", "Unit not installed"),
            State::Custom => self.pick("Ручной запуск", "Manual mode"),
            State::Unavailable => self.pick("Нет данных systemd", "No systemd data"),
        }
    }

    pub fn file_error(self, kind: io::ErrorKind) -> &'static str {
        match kind {
            io::ErrorKind::AlreadyExists | io::ErrorKind::WouldBlock => self.pick(
                "Файл изменён или занят. Откройте настройки заново.",
                "File changed or busy. Reopen the settings.",
            ),
            io::ErrorKind::PermissionDenied => self.pick(
                "Проверьте права на каталог и режим файла 0600.",
                "Check directory permissions and file mode 0600.",
            ),
            io::ErrorKind::InvalidData => self.pick(
                "Повреждён файл или указана ссылка. Проверьте конфигурацию.",
                "Invalid file or symlink. Check the configuration.",
            ),
            io::ErrorKind::NotFound => self.pick(
                "Нет файла или каталога конфигурации.",
                "Missing configuration file or directory.",
            ),
            _ => self.pick(
                "Ошибка доступа к настройкам. Проверьте файл и место на диске.",
                "Cannot access settings. Check the file and free space.",
            ),
        }
    }

    pub fn probe_error(self, kind: io::ErrorKind) -> &'static str {
        match kind {
            io::ErrorKind::PermissionDenied => self.pick(
                "Ключ отклонён. Проверьте файл и перезапуск службы.",
                "Key rejected. Check the file and restart the service.",
            ),
            io::ErrorKind::TimedOut => self.pick(
                "Нет ответа за 5 с. Проверьте службу и порт.",
                "No reply in 5 s. Check the service and port.",
            ),
            io::ErrorKind::ResourceBusy => self.pick(
                "Сервер занят. Повторите позже.",
                "Server busy. Try again later.",
            ),
            io::ErrorKind::ConnectionRefused => self.pick(
                "Нет связи. Запустите Relay или проверьте порт.",
                "Connection refused. Start Relay or check its port.",
            ),
            _ => self.pick(
                "Ошибка обмена. Проверьте адрес и версию Relay.",
                "Relay test failed. Check the address and Relay version.",
            ),
        }
    }
}
