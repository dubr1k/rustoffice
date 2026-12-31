//! Открытие, сохранение и черновики. Все функции выполняются в фоне: они
//! получают снимок документа и не держат окно.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use ro_documents::{DocumentError, DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::{Language, Localize, tr};
use ro_session::Revision;
use ro_storage::{Draft, Drafts, Fingerprint, StorageError, Stored, Versions, read, replace_from};

use crate::{Source, Tab, TabId, Target};

/// Прежний файл больше этого в историю не читается.
const MAX_KEPT: u64 = 256 << 20;

/// Прочитанный файл, готовый стать вкладкой.
pub struct Loaded {
    pub name: String,
    pub source: Source,
    pub document: OpenDocument,
}

/// Почему файл не открылся.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Refusal {
    pub reason: String,
    /// Нужен пароль, или известные не подошли.
    pub is_locked: bool,
}

impl Refusal {
    fn of(error: &DocumentError, language: Language) -> Self {
        Self {
            reason: error.localize(language),
            is_locked: matches!(error, DocumentError::Locked { .. }),
        }
    }
}

impl From<String> for Refusal {
    fn from(reason: String) -> Self {
        Self {
            reason,
            is_locked: false,
        }
    }
}

impl From<Refusal> for String {
    fn from(refusal: Refusal) -> Self {
        refusal.reason
    }
}

pub fn load(path: &Path, options: &OpenOptions, language: Language) -> Result<Loaded, Refusal> {
    let text = |error: StorageError| error.localize(language);
    // Настоящий путь: запись по ссылке должна попасть в сам файл.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_owned());
    let bytes = read(&path, options.limits.max_file_bytes).map_err(text)?;
    let revision = Fingerprint::of(&bytes);
    let extension = path.extension().unwrap_or_default().to_string_lossy();
    let document = OpenDocument::open_named(bytes, &extension, options);
    let document = document.map_err(|error| Refusal::of(&error, language))?;
    // Чужой формат становится новым документом рядом с исходником.
    let name = match document.origin() {
        Some(_) => path.with_extension(document.plain_extension()),
        None => path.clone(),
    };
    let name = name.file_name().unwrap_or_default();
    Ok(Loaded {
        name: name.to_string_lossy().into_owned(),
        source: Source { path, revision },
        document,
    })
}

/// Новый документ по файлу шаблона. Сам шаблон не меняется: у документа нет
/// места в файле, и сохранение спросит его.
pub fn from_template(
    path: &Path,
    options: &OpenOptions,
    language: Language,
) -> Result<(String, OpenDocument), String> {
    let document = load(path, options, language)?.document;
    let stem = path.file_stem().unwrap_or_default().to_string_lossy();
    Ok((format!("{stem}.{}", document.plain_extension()), document))
}

/// Имя и содержимое нового документа.
pub fn blank(kind: DocumentKind, options: &OpenOptions) -> Result<(String, OpenDocument), String> {
    let language = options.environment.language;
    let document = OpenDocument::blank(kind, options);
    let document = document.map_err(|error| error.localize(language))?;
    let name = language.pick("Без названия", "Untitled");
    Ok((format!("{name}.{}", kind.extension()), document))
}

enum Destination {
    Original(Fingerprint),
    ConfirmedCopy,
    NewCopy,
}

/// Снимок документа, который нужно записать.
pub struct SaveJob {
    target: Target,
    path: PathBuf,
    destination: Destination,
    /// Файл, из которого открыт документ, если запись идёт в другой.
    origin: Option<PathBuf>,
    document: OpenDocument,
    /// Куда положить прежнюю и новую версии.
    history: Option<Versions>,
}

/// Итог записи, который нужно вернуть вкладке.
#[derive(Debug, Clone, PartialEq)]
pub struct Saved {
    pub target: Target,
    pub stored: Stored,
    /// Почему версия не попала в историю. Сам документ при этом записан.
    pub history_error: Option<String>,
}

impl SaveJob {
    /// Записать в файл, из которого открыт документ.
    pub fn in_place(tab: &Tab) -> Option<Self> {
        let source = tab.source.as_ref()?;
        Some(Self {
            target: tab.target(),
            path: source.path.clone(),
            destination: Destination::Original(source.revision),
            origin: None,
            document: tab.document.clone(),
            history: None,
        })
    }

    /// Записать в другой файл. Существующий заменяется: об этом пользователя
    /// спросило системное окно сохранения.
    pub fn copy_to(tab: &Tab, path: PathBuf) -> Self {
        Self {
            target: tab.target(),
            path,
            destination: Destination::ConfirmedCopy,
            origin: tab.home().map(|source| source.path.clone()),
            document: tab.document.clone(),
            history: None,
        }
    }

    /// Для шаблона и автоматически дополненного имени замены не разрешали.
    pub fn new_copy(tab: &Tab, path: PathBuf) -> Self {
        Self {
            destination: Destination::NewCopy,
            ..Self::copy_to(tab, path)
        }
    }

    /// Диалог подтверждает замену только по указанному в нём пути.
    pub fn from_dialog(tab: &Tab, mut path: PathBuf) -> Self {
        let known = path.extension().map(|s| s.to_ascii_lowercase());
        if known.is_some_and(|s| tab.document.kind().extensions().iter().any(|e| s == *e)) {
            return Self::copy_to(tab, path);
        }
        path.as_mut_os_string().push(".");
        path.as_mut_os_string().push(tab.document.plain_extension());
        Self::new_copy(tab, path)
    }

    /// Сохранять версии документа.
    pub fn with_history(self, history: Option<Versions>) -> Self {
        Self { history, ..self }
    }
}

pub fn save(job: &SaveJob, language: Language) -> Result<Saved, String> {
    // Имя с расширением шаблона или документа меняет и тип файла.
    let extension = job.path.extension().unwrap_or_default();
    let bytes = job.document.write_as(&extension.to_string_lossy());
    let bytes = bytes.map_err(|error| error.localize(language))?;
    // Прежнее содержимое читается до замены: у документа, который открыли
    // впервые, это самая первая версия.
    let before = job
        .history
        .as_ref()
        .filter(|_| !matches!(job.destination, Destination::NewCopy))
        .and_then(|_| read(&job.path, MAX_KEPT).ok());
    let origin = job.origin.as_deref();
    let stored = match job.destination {
        Destination::Original(expected) => replace_from(&job.path, &bytes, &expected, None)
            .map_err(|error| error.localize(language))?,
        Destination::ConfirmedCopy => {
            crate::export::store_copy(&job.path, &bytes, origin, language)?
        }
        Destination::NewCopy => {
            crate::create(&job.path, &bytes, origin).map_err(|error| error.localize(language))?
        }
    };
    let history_error = job.history.as_ref().and_then(|history| {
        let mut kept = before.iter().map(Vec::as_slice).chain([&*bytes]);
        let failed = kept.find_map(|bytes| history.add(&stored.path, bytes, None).err());
        failed.map(|error| error.localize(language))
    });
    Ok(Saved {
        target: job.target,
        stored,
        history_error,
    })
}

impl Tab {
    /// Учитывает успешную запись. Правки, сделанные во время записи, остаются
    /// несохранёнными.
    pub fn saved(&mut self, saved: &Saved) {
        self.document.mark_saved(saved.target.revision);
        self.imported = None;
        self.source = Some(Source {
            path: saved.stored.path.clone(),
            revision: saved.stored.revision,
        });
        let name = saved.stored.path.file_name();
        if let Some(name) = name {
            self.name = name.to_string_lossy().into_owned();
        }
    }
}

/// Черновики открытых вкладок и документы, оставшиеся после сбоя.
pub struct Recovery {
    drafts: Drafts,
    /// Отличает черновики этого запуска от прежних.
    run: String,
}

/// Один писатель на карточку. После сохранения на диск следующая
/// правка получает новое имя, чтобы поздняя очистка не задела её.
pub(crate) struct DraftSlot {
    id: String,
    original_title: Option<String>,
    cancelled: AtomicBool,
}

impl DraftSlot {
    fn new(id: String, original_title: Option<String>) -> Arc<Self> {
        Arc::new(Self {
            id,
            original_title,
            cancelled: AtomicBool::new(false),
        })
    }
}

/// Снимок для черновика.
pub struct DraftJob {
    tab: TabId,
    revision: Revision,
    card: Draft,
    slot: Arc<DraftSlot>,
    document: OpenDocument,
}

impl Recovery {
    pub fn open(folder: &Path) -> Result<Self, StorageError> {
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        Ok(Self {
            drafts: Drafts::open(folder)?,
            run: format!("{:x}-{:x}", time.as_millis(), std::process::id()),
        })
    }

    /// Черновики прежних запусков, новые первыми.
    pub fn found(&self) -> Vec<Draft> {
        let mut drafts = self.drafts.list();
        drafts.retain(|draft| !draft.id.starts_with(&self.run));
        drafts
    }

    /// Снимок вкладки, если с прошлого черновика в ней что-то изменилось.
    pub fn plan(&self, tab: &mut Tab) -> Option<DraftJob> {
        let revision = tab.document.revision();
        if !tab.document.is_dirty() || tab.drafted == Some(revision) {
            return None;
        }
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let slot = tab.draft.get_or_insert_with(|| {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            DraftSlot::new(format!("{}-{number:x}", self.run), None)
        });
        // Предыдущая запись ещё идёт. Следующий таймер возьмёт свежую ревизию.
        Arc::get_mut(slot)?;
        let id = slot.id.clone();
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let source = tab.source.as_ref();
        Some(DraftJob {
            slot: Arc::clone(slot),
            tab: tab.id,
            revision,
            card: Draft {
                id,
                source: source.map(|source| source.path.clone()),
                source_revision: source.map(|source| source.revision.to_string()),
                // Не накапливаем пометки «восстановлено» после повторного сбоя.
                title: slot.original_title.as_ref().unwrap_or(&tab.name).clone(),
                extension: tab.document.plain_extension().to_owned(),
                revision: String::new(),
                saved_at: time.as_secs(),
            },
            document: tab.document.clone(),
        })
    }

    /// Записывает черновик. Возвращает вкладку и записанную ревизию.
    pub fn write(&self, job: DraftJob, language: Language) -> Result<(TabId, Revision), String> {
        let bytes = job
            .document
            .write_private()
            .map_err(|error| error.localize(language))?;
        let saved = self.drafts.save(job.card, &bytes);
        // Вкладку могли закрыть во время сериализации или замены карточки.
        if job.slot.cancelled.load(Ordering::Acquire) {
            let _ = self.drafts.remove(&job.slot.id);
        }
        saved.map_err(|error| error.localize(language))?;
        Ok((job.tab, job.revision))
    }

    /// Удаляет черновик сохранённой или намеренно закрытой вкладки.
    pub fn forget(&self, tab: &mut Tab) {
        if let Some(slot) = tab.draft.take() {
            slot.cancelled.store(true, Ordering::Release);
            let _ = self.drafts.remove(&slot.id);
        }
        tab.drafted = None;
    }

    pub fn discard(&self, draft: &Draft) -> Result<(), StorageError> {
        self.drafts.remove(&draft.id)
    }

    /// Открывает черновик как новый документ. Исходный файл не трогается,
    /// даже если он с тех пор изменился.
    pub fn restore(
        &self,
        draft: &Draft,
        options: &OpenOptions,
        language: Language,
    ) -> Result<(String, OpenDocument), Refusal> {
        let bytes = self
            .drafts
            .load(draft)
            .map_err(|error| error.localize(language))?;
        let document = OpenDocument::open_own(bytes, &draft.extension, options);
        let mut document = document.map_err(|error| Refusal::of(&error, language))?;
        document.mark_unsaved();
        let stem = Path::new(&draft.title).file_stem().unwrap_or_default();
        let (stem, extension) = (stem.to_string_lossy(), &draft.extension);
        let name = tr!(
            language,
            "{stem} (восстановлено).{extension}",
            "{stem} (recovered).{extension}"
        );
        Ok((name, document))
    }
}

impl Tab {
    /// Уже записанный снимок принадлежит восстановленной копии до её
    /// сохранения или явного отказа. Повторно записывать его не нужно.
    pub fn attach_draft(&mut self, draft: &Draft) {
        self.draft = Some(DraftSlot::new(draft.id.clone(), Some(draft.title.clone())));
        self.drafted = Some(self.document.revision());
    }

    pub fn drafted(&mut self, revision: Revision) {
        self.drafted = Some(revision);
    }
}
