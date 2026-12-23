//! Черновики несохранённых документов.

use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::temporary::{put, sync_folder};
use crate::{Fingerprint, StorageError, read};

/// Самый большой черновик, который имеет смысл читать обратно.
const LIMIT: u64 = 1 << 30;

/// Папка черновиков текущего пользователя.
#[derive(Debug, Clone)]
pub struct Drafts {
    folder: PathBuf,
}

/// Сведения о черновике. Содержимое лежит рядом отдельным файлом.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Draft {
    /// Имя черновика внутри папки.
    pub id: String,
    /// Файл, из которого открыт документ. У нового его нет.
    pub source: Option<PathBuf>,
    /// Ревизия этого файла при открытии.
    pub source_revision: Option<String>,
    pub title: String,
    pub extension: String,
    /// Ревизия содержимого черновика.
    pub revision: String,
    /// Секунды с начала 1970 года.
    pub saved_at: u64,
}

impl Drafts {
    pub fn open(folder: &Path) -> Result<Self, StorageError> {
        fs::create_dir_all(folder).map_err(|error| StorageError::io(folder, error))?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(folder, fs::Permissions::from_mode(0o700));
        }
        Ok(Self {
            folder: folder.to_owned(),
        })
    }

    /// Записывает новое состояние. Прежний черновик удаляется только после
    /// того, как новый записан и проверен.
    pub fn save(&self, mut draft: Draft, bytes: &[u8]) -> Result<Draft, StorageError> {
        check_id(&draft.id, &self.folder)?;
        draft.revision = Fingerprint::of(bytes).to_string();
        let content = self.content(&draft);
        if !content.exists() {
            put(&content, bytes)?;
        }
        let card = self.card(&draft.id);
        let text = serde_json::to_vec(&draft).unwrap_or_default();
        put(&card, &text)?;
        sync_folder(&self.folder);
        self.sweep(&draft.id, Some(&content));
        Ok(draft)
    }

    /// Целые черновики, новые первыми. Повреждённые пропускаются.
    pub fn list(&self) -> Vec<Draft> {
        let files = fs::read_dir(&self.folder).into_iter().flatten().flatten();
        let mut drafts: Vec<Draft> = files
            .filter(|file| file.path().extension().is_some_and(|name| name == "json"))
            .filter_map(|file| serde_json::from_slice(&fs::read(file.path()).ok()?).ok())
            .filter(|draft: &Draft| check_id(&draft.id, &self.folder).is_ok())
            .filter(|draft| self.load(draft).is_ok())
            .collect();
        drafts.sort_by(|a, b| b.saved_at.cmp(&a.saved_at).then(a.id.cmp(&b.id)));
        drafts
    }

    pub fn load(&self, draft: &Draft) -> Result<Vec<u8>, StorageError> {
        check_id(&draft.id, &self.folder)?;
        let path = self.content(draft);
        let bytes = read(&path, LIMIT)?;
        if Fingerprint::of(&bytes).to_string() != draft.revision {
            return Err(StorageError::Verification(path));
        }
        Ok(bytes)
    }

    /// Удаляет черновик после сохранения документа или отказа от него.
    pub fn remove(&self, id: &str) -> Result<(), StorageError> {
        check_id(id, &self.folder)?;
        let card = self.card(id);
        match fs::remove_file(&card) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                return Err(StorageError::io(&card, error));
            }
            _ => {}
        }
        self.sweep(id, None);
        Ok(())
    }

    fn card(&self, id: &str) -> PathBuf {
        self.folder.join(format!("{id}.json"))
    }

    /// Имя зависит от содержимого, поэтому карточка всегда указывает на целый
    /// файл, даже если запись следующего прервалась.
    fn content(&self, draft: &Draft) -> PathBuf {
        let short = draft.revision.get(..16).unwrap_or_default();
        self.folder.join(format!("{}.{short}.draft", draft.id))
    }

    fn sweep(&self, id: &str, keep: Option<&Path>) {
        let prefix = format!("{id}.");
        for file in fs::read_dir(&self.folder).into_iter().flatten().flatten() {
            let path = file.path();
            let name = file.file_name();
            let is_content = path.extension().is_some_and(|name| name == "draft");
            if is_content && name.to_string_lossy().starts_with(&prefix) && keep != Some(&*path) {
                let _ = fs::remove_file(path);
            }
        }
    }
}

/// Имя черновика не должно выводить за пределы папки.
fn check_id(id: &str, folder: &Path) -> Result<(), StorageError> {
    let is_plain = |symbol: char| symbol.is_ascii_alphanumeric() || symbol == '-';
    if !id.is_empty() && id.len() <= 64 && id.chars().all(is_plain) {
        Ok(())
    } else {
        Err(StorageError::NotFound(folder.join("draft")))
    }
}
