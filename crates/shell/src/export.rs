//! Запись готовых файлов рядом с открытым документом: части страниц PDF и
//! экспорта. Сам документ не меняется.

use std::path::{Path, PathBuf};

use ro_documents::OpenDocument;
use ro_i18n::{Language, Localize, tr};
use ro_storage::{Fingerprint, StorageError, Stored, read, replace_from, write_copy, write_new};

use crate::Tab;

/// Снимок документа, страницы которого записываются.
pub struct PageExport {
    document: OpenDocument,
    origin: Option<PathBuf>,
}

impl PageExport {
    pub fn new(tab: &Tab) -> Self {
        Self {
            document: tab.document.clone(),
            origin: tab.source.as_ref().map(|source| source.path.clone()),
        }
    }

    pub fn count(&self) -> usize {
        match &self.document {
            OpenDocument::Pdf(opened) => opened.session.model().pages.len(),
            _ => 0,
        }
    }

    /// Записывает страницы в файл, который выбрал пользователь. Замену
    /// существующего он уже подтвердил в системном окне.
    pub fn write(&self, pages: &[usize], path: &Path, language: Language) -> Result<(), String> {
        self.write_to(pages, path, path, language)
    }

    /// Имя могло получить расширение PDF уже после системного диалога.
    pub fn write_to(
        &self,
        pages: &[usize],
        picked: &Path,
        path: &Path,
        language: Language,
    ) -> Result<(), String> {
        let bytes = self.bytes(pages, language)?;
        store_export(picked, path, &bytes, self.origin.as_deref(), language)
    }

    /// Записывает копию без содержимого, отмеченного к удалению.
    pub fn write_redacted(&self, path: &Path, language: Language) -> Result<(), String> {
        self.write_redacted_copy(path, language, false)
    }

    pub fn write_redacted_copy(
        &self,
        path: &Path,
        language: Language,
        white: bool,
    ) -> Result<(), String> {
        self.write_redacted_to(path, path, language, white)
    }

    pub fn write_redacted_to(
        &self,
        picked: &Path,
        path: &Path,
        language: Language,
        white: bool,
    ) -> Result<(), String> {
        let mut document = self.document.clone();
        if let OpenDocument::Pdf(opened) = &mut document {
            let edit = opened.session.model().apply_redactions_with_fill(white);
            let result = edit.and_then(|edit| opened.session.commit(edit));
            result.map_err(|error| error.localize(language))?;
        }
        let bytes = document.write().map_err(|error| error.localize(language))?;
        store_export(picked, path, &bytes, self.origin.as_deref(), language)
    }

    /// Имена файлов для разделения: по одному на страницу. Ошибка, если хотя
    /// бы один уже существует: тогда не записывается ничего.
    pub fn names(
        &self,
        folder: &Path,
        stem: &str,
        language: Language,
    ) -> Result<Vec<PathBuf>, String> {
        let width = self.count().to_string().len();
        let names = (1..=self.count()).map(|number| {
            let name = format!("{stem}-{number:0width$}.pdf");
            folder.join(name)
        });
        let names: Vec<PathBuf> = names.collect();
        let mut taken = names.iter();
        match taken.find(|path| std::fs::symlink_metadata(path).is_ok()) {
            Some(path) => {
                let name = path.file_name().unwrap_or_default().to_string_lossy();
                Err(tr!(
                    language,
                    "в папке уже есть «{name}», выберите другую",
                    "the folder already has “{name}”, choose another one"
                ))
            }
            None => Ok(names),
        }
    }

    /// Записывает одну страницу в новый файл.
    pub fn write_page(&self, page: usize, path: &Path, language: Language) -> Result<(), String> {
        let bytes = self.bytes(&[page], language)?;
        let stored = create(path, &bytes, self.origin.as_deref());
        stored.map(drop).map_err(|error| error.localize(language))
    }

    fn bytes(&self, pages: &[usize], language: Language) -> Result<Vec<u8>, String> {
        let mut document = self.document.clone();
        if let OpenDocument::Pdf(opened) = &mut document {
            let edit = opened.session.model().keep_pages(pages);
            let result = edit.and_then(|edit| opened.session.commit(edit));
            result.map_err(|error| error.localize(language))?;
        }
        let bytes = document.write();
        bytes.map_err(|error| error.localize(language))
    }
}

/// Диалог подтверждает замену только по указанному в нём пути. Если
/// приложение дописало расширение, занимаем новое имя без перезаписи,
/// даже когда между выбором и выгрузкой кто-то успел создать этот файл.
pub fn store_export(
    picked: &Path,
    path: &Path,
    bytes: &[u8],
    origin: Option<&Path>,
    language: Language,
) -> Result<(), String> {
    if path.as_os_str() == picked.as_os_str() {
        store(path, bytes, origin, language)
    } else {
        create(path, bytes, origin)
            .map(drop)
            .map_err(|error| error.localize(language))
    }
}

/// Записывает готовый файл в выбранное место. Замену существующего уже
/// подтвердили в системном окне, но сам открытый документ `origin` не
/// заменяется никогда.
pub fn store(
    path: &Path,
    bytes: &[u8],
    origin: Option<&Path>,
    language: Language,
) -> Result<(), String> {
    store_copy(path, bytes, origin, language).map(drop)
}

pub(super) fn store_copy(
    path: &Path,
    bytes: &[u8],
    origin: Option<&Path>,
    language: Language,
) -> Result<Stored, String> {
    // После «Сохранить как» сама вкладка может ссылаться на файл через симлинк.
    if let Some(source) = origin
        && (source == path
            || matches!(
                (std::fs::canonicalize(source), std::fs::canonicalize(path)),
                (Ok(original), Ok(target)) if original == target
            ))
    {
        return Err(language
            .pick(
                "это открытый документ, выберите другой файл",
                "this is the open document, choose another file",
            )
            .to_owned());
    }
    let stored = match read(path, u64::MAX) {
        Ok(known) => replace_from(path, bytes, &Fingerprint::of(&known), origin),
        Err(_) => create(path, bytes, origin),
    };
    stored.map_err(|error| error.localize(language))
}

/// Записывает новый файл. В Windows он получает отметку документа о загрузке
/// из интернета.
pub fn create(path: &Path, bytes: &[u8], origin: Option<&Path>) -> Result<Stored, StorageError> {
    match origin {
        Some(origin) => write_copy(path, bytes, origin),
        None => write_new(path, bytes),
    }
}
