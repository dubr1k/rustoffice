//! Открытие исходников.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use ro_documents::OpenDocument;
use ro_i18n::{Language, Phrase};
use ro_storage::{Fingerprint, read};

use super::{Engine, Scope};
use crate::Failure;
use crate::window::{needs_file, tab_of};

/// Прочитанный и разобранный файл.
pub(super) struct Source {
    pub path: PathBuf,
    pub bytes: Arc<[u8]>,
    pub revision: Fingerprint,
    pub document: OpenDocument,
}

/// Последние открытые документы. Агент обычно читает один файл по частям, и
/// разбирать его каждый раз заново незачем.
#[derive(Default)]
pub(super) struct Cache(Mutex<Vec<Known>>);

#[derive(Clone)]
struct Known {
    revision: Fingerprint,
    language: Language,
    /// Одни и те же байты читаются по-разному: таблица или текст.
    extension: String,
    document: Arc<OpenDocument>,
}

const REMEMBERED: usize = 4;

impl Engine {
    fn bytes(&self, path: &str) -> Result<(PathBuf, Arc<[u8]>, Fingerprint), Failure> {
        if tab_of(path).is_some() {
            return Err(needs_file());
        }
        let path = self.settings.access.readable(path)?;
        let bytes = read(&path, self.settings.limits.max_file_bytes)?;
        let revision = Fingerprint::of(&bytes);
        Ok((path, bytes.into(), revision))
    }

    /// Открывает документ для правки.
    pub(super) fn open(&self, path: &str, scope: Scope) -> Result<Source, Failure> {
        let (path, bytes, revision) = self.bytes(path)?;
        let document = self.parse(&path, &bytes, scope)?;
        Ok(Source {
            path,
            bytes,
            revision,
            document,
        })
    }

    fn parse(&self, path: &Path, bytes: &Arc<[u8]>, scope: Scope) -> Result<OpenDocument, Failure> {
        let options = self.options(scope);
        let document = OpenDocument::open_named(Arc::clone(bytes), &extension(path), &options)?;
        Ok(document)
    }

    /// Открывает документ для чтения, по возможности из памяти.
    pub(super) fn view(&self, path: &str, scope: Scope) -> Result<View, Failure> {
        if let Some(tab) = self.tab(path)? {
            return Ok(View {
                path: PathBuf::from(&tab.address),
                home: tab.home.clone(),
                size: 0,
                revision: tab.revision,
                document: Arc::clone(&tab.document),
            });
        }
        let (path, bytes, revision) = self.bytes(path)?;
        let document = match self.cache.find(revision, scope.language, &extension(&path)) {
            Some(document) => document,
            None => {
                let document = Arc::new(self.parse(&path, &bytes, scope)?);
                self.cache.remember(Known {
                    revision,
                    language: scope.language,
                    extension: extension(&path),
                    document: Arc::clone(&document),
                });
                document
            }
        };
        Ok(View {
            home: Some(path.clone()),
            path,
            size: bytes.len() as u64,
            revision,
            document,
        })
    }
}

/// Документ только для чтения.
pub(super) struct View {
    pub path: PathBuf,
    /// Файл документа. У несохранённой вкладки его нет.
    pub home: Option<PathBuf>,
    pub size: u64,
    pub revision: Fingerprint,
    pub document: Arc<OpenDocument>,
}

impl Cache {
    fn find(
        &self,
        revision: Fingerprint,
        language: Language,
        extension: &str,
    ) -> Option<Arc<OpenDocument>> {
        let known = self.0.lock().ok()?;
        let mut known = known.iter();
        let found = known.find(|known| {
            known.revision == revision && known.language == language && known.extension == extension
        })?;
        Some(Arc::clone(&found.document))
    }

    fn remember(&self, own: Known) {
        if let Ok(mut known) = self.0.lock() {
            known.insert(0, own);
            known.truncate(REMEMBERED);
        }
    }
}

fn extension(path: &Path) -> String {
    let own = path.extension().unwrap_or_default();
    own.to_string_lossy().to_lowercase()
}

/// Сверяет ревизию. При расхождении называет текущую и адреса, которые
/// нужно прочитать заново.
pub(super) fn expect_revision(
    wanted: Option<&str>,
    actual: &Fingerprint,
    reread: impl FnOnce() -> Vec<String>,
) -> Result<(), Failure> {
    let Some(wanted) = wanted else {
        return Ok(());
    };
    if wanted.eq_ignore_ascii_case(&actual.to_string()) {
        return Ok(());
    }
    let message = Phrase::new(
        "файл изменился после чтения",
        "the file changed after it was read",
    );
    Err(Failure::stale(&message, actual, reread()))
}
