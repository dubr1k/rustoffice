//! Чтение файлов, на которые ссылается открытый документ.

use std::fs;
use std::path::{Component, Path, PathBuf};

use crate::{StorageError, read};

/// Читает файл рядом с документом по пути из самого документа.
///
/// Документ может быть чужим, поэтому путь не выходит из его папки, а если она
/// лежит в репозитории Git или хранилище заметок — из него. Символические
/// ссылки по пути не открываются: иначе файл из архива привёл бы на сетевой
/// диск.
pub fn read_beside(document: &Path, address: &str, limit: u64) -> Result<Vec<u8>, StorageError> {
    read(&place(document, address)?, limit)
}

/// Место файла, на который ссылается документ. Ограничения те же, что и при
/// чтении. К имени без файла добавляются расширения `extensions`.
pub fn locate_beside(
    document: &Path,
    address: &str,
    extensions: &[&str],
) -> Result<PathBuf, StorageError> {
    let own = std::iter::once(address.to_owned());
    let more = extensions.iter().map(|own| format!("{address}.{own}"));
    let mut reason = StorageError::NotFound(address.into());
    for name in own.chain(more) {
        match place(document, &name) {
            Ok(path) if path.is_file() => return Ok(path),
            Ok(path) => reason = StorageError::NotAFile(path),
            Err(StorageError::NotFound(_)) => {}
            Err(error) => return Err(error),
        }
    }
    Err(reason)
}

/// Проверенный путь к существующему файлу.
fn place(document: &Path, address: &str) -> Result<PathBuf, StorageError> {
    let (folder, root) = root_of(document)?;
    let start = if address.starts_with('/') {
        &root
    } else {
        &folder
    };
    let target = follow(start, address).filter(|target| target.starts_with(&root));
    let target = target.ok_or_else(|| StorageError::Outside(address.into()))?;
    let inner = target.strip_prefix(&root).unwrap_or(&target);
    let mut place = root.clone();
    for part in inner.components() {
        place.push(part);
        let kind = fs::symlink_metadata(&place).map_err(|error| StorageError::io(&place, error))?;
        if kind.is_symlink() {
            return Err(StorageError::Outside(place));
        }
    }
    Ok(target)
}

/// Папка документа и граница, за которую ссылки не выходят: ближайшая папка с
/// репозиторием или хранилищем заметок, иначе сама папка документа.
pub(crate) fn root_of(document: &Path) -> Result<(PathBuf, PathBuf), StorageError> {
    let folder = document.parent().unwrap_or(document);
    let folder = fs::canonicalize(folder).map_err(|error| StorageError::io(folder, error))?;
    let has = |place: &Path, name: &str| fs::symlink_metadata(place.join(name)).is_ok();
    let mut known = folder.ancestors();
    let found = known.find(|place| has(place, ".git") || has(place, ".obsidian"));
    let root = found.unwrap_or(&folder).to_owned();
    Ok((folder, root))
}

/// Путь от папки `start` без обращения к диску.
fn follow(start: &Path, address: &str) -> Option<PathBuf> {
    let mut target = start.to_owned();
    for part in address.split('/') {
        match part {
            "" | "." => {}
            ".." => target.pop().then_some(())?,
            name => {
                // В Windows имя вида `C:` заменило бы весь путь.
                let mut parts = Path::new(name).components();
                let is_plain = matches!(parts.next(), Some(Component::Normal(_)));
                (is_plain && parts.next().is_none()).then_some(())?;
                target.push(name);
            }
        }
    }
    Some(target)
}
