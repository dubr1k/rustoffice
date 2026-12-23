//! Журнал ключей операций. Повтор запроса не создаёт вторую правку.
//!
//! В журнале только отпечатки: ни путей, ни содержимого документов.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use ro_commands::ErrorCode;
use ro_i18n::{Phrase, tr};
use ro_storage::{Fingerprint, StorageError, read, replace, write_new};
use serde::{Deserialize, Serialize};

use crate::Failure;

/// Повторять запрос через месяц никто не будет.
const KEPT_FOR: Duration = Duration::from_secs(30 * 24 * 3600);

/// Запись о ключе.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
struct Entry {
    /// Отпечаток правки: источник, ревизия, операции и цель.
    change: String,
    /// Отпечаток копии, которую запрос собирался записать.
    result: String,
}

/// Что известно о ключе до записи.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Known {
    /// Копия записана этим же запросом и цела.
    Done,
    /// Ключ новый либо прежняя попытка ничего не записала.
    Pending,
}

#[derive(Debug, Clone)]
pub(crate) struct Ledger {
    folder: PathBuf,
}

impl Ledger {
    pub fn open(folder: &Path) -> Result<Self, Failure> {
        fs::create_dir_all(folder).map_err(|source| StorageError::Io {
            path: folder.to_owned(),
            source,
        })?;
        let ledger = Self {
            folder: folder.to_owned(),
        };
        ledger.forget_old();
        Ok(ledger)
    }

    fn file(&self, scope: &[u8], key: &str) -> PathBuf {
        let name = Fingerprint::of_parts(&[scope, key.as_bytes()]);
        self.folder.join(format!("{name}.json"))
    }

    fn entry(&self, path: &Path) -> Option<Entry> {
        serde_json::from_slice(&read(path, 64 * 1024).ok()?).ok()
    }

    /// Сверяет ключ с правкой и с тем, что лежит на месте результата.
    pub fn check(
        &self,
        scope: &[u8],
        key: &str,
        change: &Fingerprint,
        target: Option<&Fingerprint>,
    ) -> Result<Known, Failure> {
        let Some(entry) = self.entry(&self.file(scope, key)) else {
            return Ok(Known::Pending);
        };
        if entry.change != change.to_string() {
            return Err(Failure::with(ErrorCode::Conflict, |language| {
                tr!(
                    language,
                    "ключ «{key}» уже использован для другой правки, новой правке нужен свой",
                    "key \"{key}\" was already used for another change, a new change needs its own"
                )
            }));
        }
        match target {
            None => Ok(Known::Pending),
            Some(found) if found.to_string() == entry.result => Ok(Known::Done),
            Some(_) => Err(Failure::new(
                ErrorCode::Conflict,
                &Phrase::new(
                    "копия с этим ключом записана, но затем изменилась",
                    "the copy for this key was written and then changed",
                ),
            )),
        }
    }

    /// Запоминает намерение до записи файла. Если связь оборвётся, повтор
    /// узнает собственную копию по отпечатку.
    pub fn record(
        &self,
        scope: &[u8],
        key: &str,
        change: &Fingerprint,
        result: &Fingerprint,
    ) -> Result<(), Failure> {
        let path = self.file(scope, key);
        let entry = Entry {
            change: change.to_string(),
            result: result.to_string(),
        };
        let bytes = serde_json::to_vec(&entry).unwrap_or_default();
        match read(&path, 64 * 1024) {
            Ok(old) => replace(&path, &bytes, &Fingerprint::of(&old))?,
            Err(_) => write_new(&path, &bytes)?,
        };
        Ok(())
    }

    fn forget_old(&self) {
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let modified = file.metadata().and_then(|data| data.modified());
            let age = modified
                .ok()
                .and_then(|at| SystemTime::now().duration_since(at).ok());
            let is_entry = file.path().extension().is_some_and(|name| name == "json");
            if is_entry && age.is_some_and(|age| age > KEPT_FOR) {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}
