#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::path::{Path, PathBuf};

use crate::temporary::{Access, Temporary, fill, folder, same, sync_folder};
use crate::{Fingerprint, StorageError};

/// Записанный файл.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stored {
    pub path: PathBuf,
    pub revision: Fingerprint,
    pub size: u64,
    /// Исходник был отмечен как файл из интернета, но место записи отметку не
    /// хранит, например флешка FAT. Об этом нужно сказать пользователю: Office
    /// откроет такую копию без защищённого просмотра. Бывает только в Windows.
    pub origin_mark_dropped: bool,
}

impl Stored {
    fn new(path: &Path, bytes: &[u8], origin_mark_dropped: bool) -> Self {
        Self {
            path: path.to_owned(),
            revision: Fingerprint::of(bytes),
            size: bytes.len() as u64,
            origin_mark_dropped,
        }
    }
}

/// Отметка Windows, которую должна получить новая версия файла.
struct Origin(Option<Vec<u8>>);

impl Origin {
    /// Отметка первого файла, у которого она есть.
    fn of(paths: &[Option<&Path>]) -> Self {
        #[cfg(windows)]
        {
            Self(
                paths
                    .iter()
                    .flatten()
                    .find_map(|path| windows::read_origin(path)),
            )
        }
        #[cfg(not(windows))]
        {
            let _ = paths;
            Self(None)
        }
    }

    /// Ставит отметку на файл. Возвращает `true`, если отметку пришлось
    /// потерять. Запись документа из-за этого не прерывается: так же
    /// поступает Проводник при копировании на том без потоков.
    fn put(&self, path: &Path) -> bool {
        #[cfg(windows)]
        {
            self.0
                .as_ref()
                .is_some_and(|mark| windows::write_origin(path, mark).is_err())
        }
        #[cfg(not(windows))]
        {
            let _ = path;
            false
        }
    }

    fn is_some(&self) -> bool {
        self.0.is_some()
    }
}

/// Читает обычный файл не больше `limit` байт.
pub fn read(path: &Path, limit: u64) -> Result<Vec<u8>, StorageError> {
    // Открытие канала без писателя зависло бы, поэтому вид проверяется заранее.
    let kind = fs::metadata(path).map_err(|error| StorageError::io(path, error))?;
    if !kind.is_file() {
        return Err(StorageError::NotAFile(path.to_owned()));
    }
    let too_large = || StorageError::TooLarge {
        path: path.to_owned(),
        limit,
    };
    if kind.len() > limit {
        return Err(too_large());
    }
    let file = File::open(path).map_err(|error| StorageError::io(path, error))?;
    let mut bytes = Vec::with_capacity(kind.len() as usize);
    // Файл мог вырасти после проверки размера.
    let count = file
        .take(limit.saturating_add(1))
        .read_to_end(&mut bytes)
        .map_err(|error| StorageError::io(path, error))?;
    if count as u64 > limit {
        return Err(too_large());
    }
    Ok(bytes)
}

/// Записывает новый файл. Существующий никогда не заменяется.
pub fn write_new(target: &Path, bytes: &[u8]) -> Result<Stored, StorageError> {
    write_new_from(target, bytes, None)
}

/// Записывает новую копию документа, прочитанного из `source`. В Windows
/// копия получает отметку исходника о файле из интернета.
pub fn write_copy(target: &Path, bytes: &[u8], source: &Path) -> Result<Stored, StorageError> {
    write_new_from(target, bytes, Some(source))
}

fn write_new_from(
    target: &Path,
    bytes: &[u8],
    source: Option<&Path>,
) -> Result<Stored, StorageError> {
    if fs::symlink_metadata(target).is_ok() {
        return Err(StorageError::Exists(target.to_owned()));
    }
    let origin = Origin::of(&[source]);
    let temporary = Temporary::write(target, bytes, Access::Usual)?;
    let mut dropped = origin.put(temporary.path());
    // Прямая запись создаёт файл заново, отметку ставим на него ещё раз.
    if place_new(temporary, target, bytes)? == Placed::Directly && origin.is_some() {
        dropped = origin.put(target);
    }
    sync_folder(folder(target));
    Ok(Stored::new(target, bytes, dropped))
}

/// Как новый файл занял своё имя.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Placed {
    /// Временный файл стал целью вместе со своими потоками.
    Moved,
    /// Цель записана заново, временный файл удалён.
    Directly,
}

fn place_new(temporary: Temporary, target: &Path, bytes: &[u8]) -> Result<Placed, StorageError> {
    #[cfg(target_os = "macos")]
    if macos::try_move_new(temporary.path(), target)? {
        temporary.moved();
        return Ok(Placed::Moved);
    }

    match fs::hard_link(temporary.path(), target) {
        Ok(()) => Ok(Placed::Moved),
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {
            Err(StorageError::Exists(target.to_owned()))
        }
        // FAT, часть сетевых папок и облачных дисков не знают жёстких ссылок.
        Err(_) => write_directly(target, bytes).map(|()| Placed::Directly),
    }
}

/// Создаёт файл сразу под нужным именем. Неполный файл удаляется.
fn write_directly(target: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(target)
        .map_err(|error| StorageError::io(target, error))?;
    let outcome = fill(&mut file, bytes).map_err(|error| StorageError::io(target, error));
    drop(file);
    let outcome = outcome.and_then(|()| {
        same(target, bytes)
            .then_some(())
            .ok_or_else(|| StorageError::Verification(target.to_owned()))
    });
    if outcome.is_err() {
        let _ = fs::remove_file(target);
    }
    outcome
}

/// Заменяет файл пользователя. `expected` — ревизия, которую он открывал: если
/// файл с тех пор изменился, замена отклоняется и оригинал остаётся прежним.
pub fn replace(
    target: &Path,
    bytes: &[u8],
    expected: &Fingerprint,
) -> Result<Stored, StorageError> {
    replace_from(target, bytes, expected, None)
}

/// Заменяет файл содержимым документа, прочитанного из `source`, например
/// при «Сохранить как» поверх другого файла. В Windows новая версия получает
/// отметку исходника о файле из интернета, а без неё — отметку прежнего файла.
pub fn replace_from(
    target: &Path,
    bytes: &[u8],
    expected: &Fingerprint,
    source: Option<&Path>,
) -> Result<Stored, StorageError> {
    // Ссылка сохраняется, меняется файл, на который она указывает.
    let real = fs::canonicalize(target).map_err(|error| StorageError::io(target, error))?;
    let unchanged = || match read(&real, u64::MAX - 1) {
        Ok(current) if Fingerprint::of(&current) == *expected => Ok(()),
        Ok(_) => Err(StorageError::ChangedOutside(target.to_owned())),
        Err(error) => Err(error),
    };
    unchanged()?;
    let temporary = Temporary::write(&real, bytes, Access::Owner)?;
    if let Ok(known) = fs::metadata(&real) {
        let _ = fs::set_permissions(temporary.path(), known.permissions());
    }
    // Новая версия заменит файл целиком: отметка Windows о происхождении
    // ставится заранее, иначе её унесла бы замена.
    let dropped = Origin::of(&[source, Some(&real)]).put(temporary.path());
    // Запись большого файла занимает время, поэтому проверка повторяется.
    rename_over(target, unchanged, || fs::rename(temporary.path(), &real))?;
    temporary.moved();
    sync_folder(folder(&real));
    Ok(Stored::new(target, bytes, dropped))
}

/// Ставит новую версию на место прежней одним переименованием.
///
/// В Windows замену открытого файла система отклоняет кодом 5 или 32, пока
/// файл держит другая программа: антивирус, поиск, синхронизация. Обычно это
/// доли секунды, поэтому попытка повторяется до секунды с растущей паузой.
fn rename_over(
    target: &Path,
    check: impl Fn() -> Result<(), StorageError>,
    mut rename: impl FnMut() -> io::Result<()>,
) -> Result<(), StorageError> {
    #[cfg(windows)]
    {
        let mut pause = std::time::Duration::from_millis(2);
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(1);
        loop {
            check()?;
            match rename() {
                Err(error)
                    if matches!(error.raw_os_error(), Some(5 | 32))
                        && std::time::Instant::now() < deadline =>
                {
                    std::thread::sleep(pause);
                    pause = (pause * 2).min(std::time::Duration::from_millis(100));
                }
                result => return result.map_err(|error| StorageError::io(target, error)),
            }
        }
    }
    #[cfg(not(windows))]
    {
        check()?;
        rename().map_err(|error| StorageError::io(target, error))
    }
}

#[cfg(all(test, windows))]
mod retry_tests {
    use super::*;
    use std::cell::Cell;

    #[test]
    fn rechecks_version_before_retrying_busy_rename() {
        for code in [5, 32] {
            for changed in [false, true] {
                let version = Cell::new("old");
                let attempts = Cell::new(0);
                let path = Path::new("document");
                let result = rename_over(
                    path,
                    || {
                        if version.get() == "old" {
                            Ok(())
                        } else {
                            Err(StorageError::ChangedOutside(path.to_owned()))
                        }
                    },
                    || {
                        attempts.set(attempts.get() + 1);
                        if attempts.get() == 1 {
                            if changed {
                                version.set("foreign");
                            }
                            Err(io::Error::from_raw_os_error(code))
                        } else {
                            Ok(())
                        }
                    },
                );
                if changed {
                    assert!(
                        matches!(&result, Err(StorageError::ChangedOutside(actual)) if actual == path)
                    );
                    assert_eq!(attempts.get(), 1);
                    assert_eq!(version.get(), "foreign");
                } else {
                    assert!(result.is_ok());
                    assert_eq!(attempts.get(), 2);
                }
            }
        }
    }
}
