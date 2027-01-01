//! Прежние версии сохранённых документов. Лежат в папке данных программы,
//! рядом с самим документом ничего не появляется.

use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::temporary::{put, snapshot, sync_folder};
use crate::{Fingerprint, StorageError, read};

/// Безымянных версий у одного документа.
const MAX_VERSIONS: usize = 50;
/// Место, которое занимают безымянные версии одного документа.
const MAX_DOCUMENT: u64 = 256 << 20;
/// Место всех документов вместе.
const MAX_TOTAL: u64 = 2 << 30;
/// Файл больше этого в историю не попадает.
const MAX_FILE: u64 = 128 << 20;
const MAX_INDEX: u64 = 4 << 20;

/// Списки меняют по одному: окна программы сохраняют документы одновременно.
static CHANGES: Mutex<()> = Mutex::new(());

/// Сохранённое состояние документа.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Version {
    /// Ревизия содержимого.
    pub revision: String,
    /// Секунды с начала 1970 года.
    pub saved_at: u64,
    pub size: u64,
    /// Версия с названием не удаляется, когда не хватает места.
    #[serde(default)]
    pub name: Option<String>,
}

/// История документов текущего пользователя.
#[derive(Debug, Clone)]
pub struct Versions {
    folder: PathBuf,
}

/// Одна запись списка вместе с её историей.
struct Place {
    folder: PathBuf,
    version: Version,
}

impl Versions {
    pub fn open(folder: &Path) -> Result<Self, StorageError> {
        private(folder)?;
        Ok(Self {
            folder: folder.to_owned(),
        })
    }

    /// Папка истории документа. Сам путь в ней не записан.
    fn home(&self, path: &Path) -> PathBuf {
        let path = fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
        let name = Fingerprint::of(path.as_os_str().as_encoded_bytes()).to_string();
        self.folder.join(&name[..32])
    }

    /// Версии документа, новые первыми.
    pub fn list(&self, path: &Path) -> Vec<Version> {
        index(&self.home(path)).unwrap_or_default()
    }

    /// Содержимое версии. Повреждённая не отдаётся.
    pub fn load(&self, path: &Path, version: &Version) -> Result<Vec<u8>, StorageError> {
        let content = content(&self.home(path), version)?;
        let bytes = read(&content, MAX_FILE)?;
        match Fingerprint::of(&bytes).to_string() == version.revision {
            true => Ok(bytes),
            false => Err(StorageError::Verification(content)),
        }
    }

    /// Запоминает состояние документа. Повтор последнего не записывается, но
    /// может получить название. `false` — файл слишком велик.
    pub fn add(&self, path: &Path, bytes: &[u8], name: Option<&str>) -> Result<bool, StorageError> {
        let size = bytes.len() as u64;
        if size > MAX_FILE {
            return Ok(false);
        }
        let _turn = turn();
        let home = self.home(path);
        private(&home)?;
        let revision = Fingerprint::of(bytes).to_string();
        let mut versions = index(&home)?;
        let before = snapshots(&home, &versions);
        let name = name.map(str::to_owned);
        let place = home.join(format!("{revision}.version"));
        snapshot(&place, bytes)?;
        match versions.first_mut() {
            Some(last) if last.revision == revision => {
                if name.is_none() || last.name == name {
                    return Ok(true);
                }
                last.name = name;
            }
            _ => {
                let time = SystemTime::now().duration_since(UNIX_EPOCH);
                let version = Version {
                    revision,
                    saved_at: time.map_or(0, |time| time.as_secs()),
                    size,
                    name,
                };
                versions.insert(0, version);
            }
        }
        thin(&mut versions);
        store(&home, &versions, before)?;
        self.limit(&home);
        Ok(true)
    }

    /// Удаляет одну версию.
    pub fn remove(&self, path: &Path, version: &Version) -> Result<(), StorageError> {
        let _turn = turn();
        let home = self.home(path);
        let mut versions = index(&home)?;
        let before = snapshots(&home, &versions);
        versions.retain(|known| known != version);
        store(&home, &versions, before)
    }

    /// Удаляет всю историю документа.
    pub fn forget(&self, path: &Path) -> Result<(), StorageError> {
        let _turn = turn();
        erase(&self.home(path))
    }

    /// Удаляет историю всех документов, в том числе уже удалённых с диска.
    pub fn forget_all(&self) -> Result<(), StorageError> {
        let _turn = turn();
        erase(&self.folder)?;
        private(&self.folder)
    }

    /// Держит общий размер в пределах: первыми уходят самые старые
    /// безымянные версии других документов. Последняя версия остаётся.
    fn limit(&self, current: &Path) {
        let homes = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let homes = homes.map(|home| home.path()).filter(|home| home.is_dir());
        let mut total = 0;
        let mut old: Vec<Place> = Vec::new();
        for folder in homes {
            let Ok(versions) = index(&folder) else {
                continue;
            };
            total += versions.iter().map(|version| version.size).sum::<u64>();
            if folder != current {
                let spare = versions.into_iter().skip(1);
                let spare = spare.filter(|version| version.name.is_none());
                old.extend(spare.map(|version| Place {
                    folder: folder.clone(),
                    version,
                }));
            }
        }
        old.sort_by_key(|place| place.version.saved_at);
        for Place { folder, version } in old {
            if total <= MAX_TOTAL {
                break;
            }
            let Ok(mut versions) = index(&folder) else {
                continue;
            };
            let before = snapshots(&folder, &versions);
            versions.retain(|known| *known != version);
            if store(&folder, &versions, before).is_ok() {
                total = total.saturating_sub(version.size);
            }
        }
    }
}

fn turn() -> MutexGuard<'static, ()> {
    CHANGES.lock().unwrap_or_else(PoisonError::into_inner)
}

fn erase(folder: &Path) -> Result<(), StorageError> {
    match fs::remove_dir_all(folder) {
        Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
            Err(StorageError::io(folder, error))
        }
        _ => Ok(()),
    }
}

/// Папка, которую читает только владелец: в ней содержимое его документов.
fn private(folder: &Path) -> Result<(), StorageError> {
    fs::create_dir_all(folder).map_err(|error| StorageError::io(folder, error))?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));
    }
    Ok(())
}

/// Для просмотра можно пропустить недоступную историю. Для записи только
/// отсутствие списка означает, что он пуст. Иначе потеряем прежние версии.
fn index(home: &Path) -> Result<Vec<Version>, StorageError> {
    let path = home.join("index.json");
    let bytes = match read(&path, MAX_INDEX) {
        Ok(bytes) => bytes,
        Err(StorageError::NotFound(_)) => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    let versions: Vec<Version> =
        serde_json::from_slice(&bytes).map_err(|_| StorageError::Verification(path.clone()))?;
    if versions
        .iter()
        .any(|entry| entry.size > MAX_FILE || Fingerprint::parse(&entry.revision).is_none())
    {
        return Err(StorageError::Verification(path));
    }
    Ok(versions)
}

/// Ревизия из списка не должна выводить за пределы папки.
fn content(home: &Path, version: &Version) -> Result<PathBuf, StorageError> {
    match Fingerprint::parse(&version.revision) {
        Some(revision) => Ok(home.join(format!("{revision}.version"))),
        None => Err(StorageError::NotFound(home.to_owned())),
    }
}

fn snapshots(home: &Path, versions: &[Version]) -> HashSet<PathBuf> {
    versions
        .iter()
        .filter_map(|entry| content(home, entry).ok())
        .collect()
}

/// После записи можно удалять только файлы, числившиеся в прежнем списке.
/// После аварии рядом могут остаться снимки, ещё не попавшие в него.
fn store(home: &Path, versions: &[Version], before: HashSet<PathBuf>) -> Result<(), StorageError> {
    let path = home.join("index.json");
    let text =
        serde_json::to_vec(versions).map_err(|_| StorageError::Verification(path.clone()))?;
    if text.len() as u64 > MAX_INDEX {
        return Err(StorageError::TooLarge {
            path,
            limit: MAX_INDEX,
        });
    }
    put(&path, &text)?;
    sync_folder(home);
    for obsolete in before.difference(&snapshots(home, versions)) {
        let _ = fs::remove_file(obsolete);
    }
    Ok(())
}

/// Убирает лишние безымянные версии, начиная со старых.
fn thin(versions: &mut Vec<Version>) {
    let (mut count, mut size) = (0, 0);
    let mut is_first = true;
    versions.retain(|version| {
        if version.name.is_some() {
            is_first = false;
            return true;
        }
        count += 1;
        size += version.size;
        std::mem::take(&mut is_first) || (count <= MAX_VERSIONS && size <= MAX_DOCUMENT)
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(saved_at: u64, size: u64, name: Option<&str>) -> Version {
        Version {
            revision: Fingerprint::of(&saved_at.to_be_bytes()).to_string(),
            saved_at,
            size,
            name: name.map(str::to_owned),
        }
    }

    #[test]
    fn named_and_last_versions_stay() {
        let mut versions = vec![
            version(3, MAX_DOCUMENT * 2, None),
            version(2, 10, None),
            version(1, 10, Some("Договор")),
        ];
        thin(&mut versions);
        let left: Vec<u64> = versions.iter().map(|version| version.saved_at).collect();
        assert_eq!(left, [3, 1]);
    }

    #[test]
    fn versions_are_kept_and_forgotten() {
        let folder = std::env::temp_dir().join(format!("ro-versions-{}", std::process::id()));
        let versions = Versions::open(&folder).unwrap();
        let path = folder.join("report.md");
        for text in ["one", "two", "two"] {
            assert!(versions.add(&path, text.as_bytes(), None).unwrap());
        }
        let list = versions.list(&path);
        assert_eq!(list.len(), 2);
        assert_eq!(versions.load(&path, &list[1]).unwrap(), b"one");
        versions.remove(&path, &list[1]).unwrap();
        assert_eq!(versions.list(&path), list[..1]);
        versions.forget(&path).unwrap();
        assert!(versions.list(&path).is_empty());
        fs::remove_dir_all(&folder).unwrap();
    }
}
