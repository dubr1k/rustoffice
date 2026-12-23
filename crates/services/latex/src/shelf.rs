//! Чтение файлов проекта.

use std::cell::Cell;
use std::path::{Path, PathBuf};

use ro_codecs::Limits;
use ro_latex::{Absent, Shelf};
use ro_markdown_format::MarkdownFile;
use ro_storage::{StorageError, locate_beside, read};

use crate::Desk;

/// Файл исходника больше этого не читается.
const MAX_FILE: u64 = 16 << 20;
/// Все файлы проекта вместе.
const MAX_TOTAL: u64 = 128 << 20;

/// Папка главного файла.
pub struct Folder<'a> {
    main: &'a Path,
    desk: &'a Desk<'a>,
    left: Cell<u64>,
}

impl<'a> Folder<'a> {
    pub fn new(main: &'a Path, desk: &'a Desk<'a>) -> Self {
        Self {
            main,
            desk,
            left: Cell::new(MAX_TOTAL),
        }
    }

    /// Проверенное место файла, на который ссылается документ.
    pub fn locate(&self, path: &str) -> Result<PathBuf, Absent> {
        // Путь от корня диска проекту не принадлежит.
        if path.is_empty() || path.starts_with('/') || path.contains(':') {
            return Err(Absent::Refused);
        }
        let found = locate_beside(self.main, path, &[]).map_err(|error| match error {
            StorageError::NotFound(_) => Absent::NotFound,
            _ => Absent::Refused,
        })?;
        match (self.desk.allows)(&found) {
            true => Ok(found),
            false => Err(Absent::Refused),
        }
    }

    /// Файл проекта целиком: рисунок или код.
    pub fn bytes(&self, path: &str, limit: u64) -> Result<Vec<u8>, Absent> {
        let path = self.locate(path)?;
        read(&path, limit).map_err(|_| Absent::Refused)
    }
}

impl Shelf for Folder<'_> {
    fn read(&self, path: &str) -> Result<String, Absent> {
        let text = text(&self.locate(path)?, self.desk)?;
        let left = self.left.get().checked_sub(text.len() as u64);
        self.left.set(left.ok_or(Absent::Refused)?);
        Ok(text)
    }

    fn has(&self, path: &str) -> bool {
        self.locate(path).is_ok()
    }
}

/// Текст файла: из открытой вкладки или с диска.
pub(crate) fn text(path: &Path, desk: &Desk<'_>) -> Result<String, Absent> {
    if let Some(text) = desk.open.get(path) {
        return Ok(text.clone());
    }
    let bytes = read(path, MAX_FILE).map_err(|error| match error {
        StorageError::NotFound(_) => Absent::NotFound,
        _ => Absent::Refused,
    })?;
    let opened = MarkdownFile::open(&bytes, Limits::default());
    let (_, source) = opened.map_err(|_| Absent::Refused)?;
    Ok(source.text().to_owned())
}
