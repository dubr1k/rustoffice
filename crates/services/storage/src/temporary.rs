use std::collections::hash_map::RandomState;
use std::fs::{self, File, OpenOptions};
use std::hash::{BuildHasher, Hasher};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

use crate::StorageError;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Access {
    /// Обычные права нового файла с учётом настроек пользователя.
    Usual,
    /// Только владелец: права оригинала могут быть строже обычных.
    Owner,
}

impl Access {
    fn options(self) -> OpenOptions {
        let mut options = OpenOptions::new();
        options.write(true);
        #[cfg(unix)]
        if self == Self::Owner {
            std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        }
        options
    }
}

/// Временный файл рядом с целью. Если запись прервалась, он удаляется.
pub(crate) struct Temporary {
    path: PathBuf,
    keep: bool,
}

impl Temporary {
    /// Записывает данные, сбрасывает на диск и сверяет прочитанное обратно.
    /// `access` ограничивает чтение файла, пока он не занял место цели.
    pub fn write(target: &Path, bytes: &[u8], access: Access) -> Result<Self, StorageError> {
        let folder = folder(target);
        let name = target.file_name().unwrap_or_default().to_string_lossy();
        // Длинное имя не должно упереться в предел файловой системы.
        let short: String = name.chars().take(40).collect();
        for _ in 0..16 {
            let random = RandomState::new().build_hasher().finish();
            let path = folder.join(format!(".{short}.{random:016x}.tmp"));
            let mut file = match access.options().create_new(true).open(&path) {
                Ok(file) => file,
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(StorageError::io(&path, error)),
            };
            let temporary = Self { path, keep: false };
            fill(&mut file, bytes).map_err(|error| StorageError::io(target, error))?;
            drop(file);
            if !same(&temporary.path, bytes) {
                return Err(StorageError::Verification(target.to_owned()));
            }
            return Ok(temporary);
        }
        Err(StorageError::Exists(target.to_owned()))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Файл переименован, удалять нечего.
    pub fn moved(mut self) {
        self.keep = true;
    }
}

impl Drop for Temporary {
    fn drop(&mut self) {
        if !self.keep {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Кладёт файл данных программы одним действием. Читать его может только
/// владелец.
pub(crate) fn put(target: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    let temporary = Temporary::write(target, bytes, Access::Owner)?;
    fs::rename(temporary.path(), target).map_err(|error| StorageError::io(target, error))?;
    temporary.moved();
    Ok(())
}

/// После сбоя имя будущего снимка уже может быть занято неполным файлом.
/// До публикации карточки проверяем и повторно используемые данные.
pub(crate) fn snapshot(path: &Path, bytes: &[u8]) -> Result<(), StorageError> {
    match fs::symlink_metadata(path) {
        Ok(info) if !info.is_file() => return Err(StorageError::NotAFile(path.to_owned())),
        Ok(info) if info.len() == bytes.len() as u64 && same(path, bytes) => return Ok(()),
        Ok(_) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(StorageError::io(path, error)),
    }
    put(path, bytes)?;
    sync_folder(folder(path));
    Ok(())
}

pub(crate) fn folder(target: &Path) -> &Path {
    match target.parent() {
        Some(folder) if !folder.as_os_str().is_empty() => folder,
        _ => Path::new("."),
    }
}

pub(crate) fn fill(file: &mut File, bytes: &[u8]) -> io::Result<()> {
    file.write_all(bytes)?;
    file.sync_all()
}

/// Сравнивает файл с ожидаемым содержимым, не загружая его целиком.
pub(crate) fn same(path: &Path, bytes: &[u8]) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut rest = bytes;
    let mut buffer = vec![0; 64 * 1024];
    loop {
        match file.read(&mut buffer) {
            Ok(0) => return rest.is_empty(),
            Ok(count) => match rest.strip_prefix(&buffer[..count]) {
                Some(left) => rest = left,
                None => return false,
            },
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(_) => return false,
        }
    }
}

/// Сбрасывает на диск запись о файле. Не каждая система это поддерживает.
pub(crate) fn sync_folder(folder: &Path) {
    #[cfg(unix)]
    if let Ok(folder) = File::open(folder) {
        let _ = folder.sync_all();
    }
    #[cfg(not(unix))]
    let _ = folder;
}
