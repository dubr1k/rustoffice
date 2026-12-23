//! Поиск заметки по имени из ссылки `[[имя]]`.

use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};

use crate::StorageError;
use crate::beside::{locate_beside, root_of};

/// Больше записей за один поиск не просматривается.
const MOST: usize = 50_000;
/// Записи заметок. У ссылки расширение обычно не указано.
const EXTENSIONS: [&str; 2] = ["md", "markdown"];
/// Папки программ: заметок в них нет, а файлов очень много.
const SKIPPED: [&str; 3] = ["node_modules", "target", "__pycache__"];

/// Находит заметку в папке документа, а если документ лежит в хранилище
/// заметок или репозитории — во всех его папках. Ближняя заметка важнее.
///
/// Символические ссылки и скрытые папки не просматриваются.
pub fn find_note(document: &Path, name: &str) -> Result<PathBuf, StorageError> {
    // Имя с папкой или файл рядом: искать не нужно.
    if let Ok(found) = locate_beside(document, name, &EXTENSIONS) {
        return Ok(found);
    }
    let (folder, root) = root_of(document)?;
    let wanted = name.trim_matches('/').to_lowercase();
    let mut left = MOST;
    let found = search(&folder, &wanted, &mut left);
    let found = found.or_else(|| search(&root, &wanted, &mut left));
    found.ok_or_else(|| StorageError::NotFound(name.into()))
}

/// Обходит папки по уровням, поэтому первой находится ближняя заметка.
fn search(start: &Path, wanted: &str, left: &mut usize) -> Option<PathBuf> {
    let mut folders = VecDeque::from([start.to_owned()]);
    while let Some(folder) = folders.pop_front() {
        let Ok(entries) = fs::read_dir(&folder) else {
            continue;
        };
        let mut files = Vec::new();
        for entry in entries.flatten() {
            *left = left.checked_sub(1)?;
            let (Ok(kind), name) = (entry.file_type(), entry.file_name()) else {
                continue;
            };
            let Some(name) = name.to_str().filter(|name| !name.starts_with('.')) else {
                continue;
            };
            if kind.is_dir() && !SKIPPED.contains(&name) {
                folders.push_back(entry.path());
            } else if kind.is_file() {
                files.push(entry.path());
            }
        }
        // Порядок записей в папке от системы не зависит.
        files.sort();
        let found = files
            .into_iter()
            .find(|path| is_wanted(path, start, wanted));
        if found.is_some() {
            return found;
        }
    }
    None
}

/// Совпадает ли конец пути с именем из ссылки. Регистр не важен.
fn is_wanted(path: &Path, start: &Path, wanted: &str) -> bool {
    let Some(inner) = path.strip_prefix(start).ok().and_then(Path::to_str) else {
        return false;
    };
    let own = inner.replace('\\', "/").to_lowercase();
    let is_same = |own: &str| {
        let rest = own.strip_suffix(wanted);
        rest.is_some_and(|rest| rest.is_empty() || rest.ends_with('/'))
    };
    let plain = own.rsplit_once('.');
    let plain = plain.filter(|(_, extension)| EXTENSIONS.contains(extension));
    is_same(&own) || plain.is_some_and(|(plain, _)| is_same(plain))
}
