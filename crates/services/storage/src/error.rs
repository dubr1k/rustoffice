use std::io;
use std::path::{Path, PathBuf};

use ro_i18n::{Language, Localize, Phrase, localized_error, tr};

#[derive(Debug)]
pub enum StorageError {
    /// Файл с таким именем уже есть. Новая копия его не заменяет.
    Exists(PathBuf),
    NotFound(PathBuf),
    /// Каталог, канал или устройство вместо обычного файла.
    NotAFile(PathBuf),
    /// Путь из документа ведёт за пределы его папки.
    Outside(PathBuf),
    TooLarge {
        path: PathBuf,
        limit: u64,
    },
    /// Файл изменила другая программа.
    ChangedOutside(PathBuf),
    /// Перечитанное содержимое отличается от записанного.
    Verification(PathBuf),
    Io {
        path: PathBuf,
        source: io::Error,
    },
}

impl StorageError {
    pub(crate) fn io(path: &Path, source: io::Error) -> Self {
        let path = path.to_owned();
        match source.kind() {
            io::ErrorKind::NotFound => Self::NotFound(path),
            io::ErrorKind::AlreadyExists => Self::Exists(path),
            _ => Self::Io { path, source },
        }
    }

    /// Имеет ли смысл повторить запись позже.
    pub fn is_temporary(&self) -> bool {
        matches!(self, Self::Io { .. } | Self::Verification(_))
    }
}

/// Причина из системы. Частые случаи переведены, остальные показаны кодом.
fn reason(error: &io::Error, language: Language) -> String {
    let phrase = match error.kind() {
        io::ErrorKind::PermissionDenied => Phrase::new("нет прав доступа", "permission denied"),
        io::ErrorKind::StorageFull => Phrase::new("на диске нет места", "the disk is full"),
        io::ErrorKind::QuotaExceeded => Phrase::new("превышена квота", "the quota is exceeded"),
        io::ErrorKind::FileTooLarge => Phrase::new(
            "файл больше, чем допускает система",
            "the file is larger than the system allows",
        ),
        io::ErrorKind::ReadOnlyFilesystem => {
            Phrase::new("диск доступен только для чтения", "the disk is read only")
        }
        io::ErrorKind::InvalidFilename => Phrase::new("недопустимое имя", "invalid file name"),
        io::ErrorKind::ResourceBusy => Phrase::new("файл занят", "the file is busy"),
        io::ErrorKind::NotADirectory => Phrase::new("это не папка", "not a folder"),
        _ => {
            return match error.raw_os_error() {
                Some(code) => tr!(language, "системная ошибка {code}", "system error {code}"),
                None => tr!(language, "ошибка ввода-вывода", "input/output error"),
            };
        }
    };
    phrase.get(language).to_owned()
}

impl Localize for StorageError {
    fn localize(&self, language: Language) -> String {
        match self {
            Self::Exists(path) => {
                let path = path.display();
                tr!(
                    language,
                    "файл уже существует: {path}",
                    "the file already exists: {path}"
                )
            }
            Self::NotFound(path) => {
                let path = path.display();
                tr!(
                    language,
                    "файл или папка не найдены: {path}",
                    "file or folder not found: {path}"
                )
            }
            Self::NotAFile(path) => {
                let path = path.display();
                tr!(
                    language,
                    "это не обычный файл: {path}",
                    "not a regular file: {path}"
                )
            }
            Self::Outside(path) => {
                let path = path.display();
                tr!(
                    language,
                    "файл вне папки документа: {path}",
                    "the file is outside the document folder: {path}"
                )
            }
            Self::TooLarge { path, limit } => {
                let (path, limit) = (path.display(), limit / (1 << 20));
                tr!(
                    language,
                    "файл больше {limit} МиБ: {path}",
                    "the file is larger than {limit} MiB: {path}"
                )
            }
            Self::ChangedOutside(path) => {
                let path = path.display();
                tr!(
                    language,
                    "файл изменила другая программа: {path}",
                    "another program changed the file: {path}"
                )
            }
            Self::Verification(path) => {
                let path = path.display();
                tr!(
                    language,
                    "записанные данные не совпали с исходными: {path}",
                    "the written data does not match the source: {path}"
                )
            }
            Self::Io { path, source } => {
                let (path, reason) = (path.display(), reason(source, language));
                tr!(language, "{reason}: {path}", "{reason}: {path}")
            }
        }
    }
}

localized_error!(StorageError);
