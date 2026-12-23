//! Недавние и избранные файлы. Список хранится только на этом компьютере,
//! отдельно от настроек: в нём есть пути документов.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use ro_i18n::Phrase;
use ro_storage::read;
use serde::{Deserialize, Serialize};

use crate::app::App;
use crate::jobs::Report;
use crate::settings;

const MAX_BYTES: u64 = 1024 * 1024;
/// Недавних файлов в списке. Избранные не вытесняются.
const MAX_RECENT: usize = 30;
const MAX_FAVORITES: usize = 200;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Known {
    pub path: PathBuf,
    /// Секунды от начала эпохи Unix.
    pub opened_at: u64,
    #[serde(default)]
    pub is_favorite: bool,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    /// Новые первыми.
    files: Vec<Known>,
    /// Пользователь попросил не запоминать открытые файлы.
    pub is_paused: bool,
}

/// Что сделать со списком.
#[derive(Debug, Clone)]
pub enum LibraryEdit {
    Favorite(PathBuf, bool),
    Forget(PathBuf),
    /// Забыть недавние. Избранные остаются.
    Clear,
    Pause(bool),
}

impl Library {
    /// Повреждённый список не мешает запуску: он начинается заново.
    pub fn load(folder: &Path) -> Self {
        let bytes = read(&place(folder), MAX_BYTES).unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn favorites(&self) -> impl Iterator<Item = &Known> {
        self.files.iter().filter(|file| file.is_favorite)
    }

    pub fn recent(&self) -> impl Iterator<Item = &Known> {
        self.files.iter().filter(|file| !file.is_favorite)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites().any(|file| file.path == path)
    }

    /// Файл открыт или записан.
    fn note(&mut self, path: &Path, now: u64) {
        // Путь не в UTF-8 в списке не записать.
        if path.to_str().is_none() {
            return;
        }
        let known = self.files.iter().position(|file| file.path == path);
        let mut file = match known {
            Some(index) => self.files.remove(index),
            None if self.is_paused => return,
            None => Known {
                path: path.to_owned(),
                opened_at: now,
                is_favorite: false,
            },
        };
        file.opened_at = now;
        self.files.insert(0, file);
        self.trim();
    }

    fn change(&mut self, edit: &LibraryEdit, now: u64) {
        match edit {
            LibraryEdit::Favorite(path, is_on) => {
                let known = self.files.iter_mut().find(|file| file.path == *path);
                match known {
                    Some(file) => file.is_favorite = *is_on,
                    None if *is_on && path.to_str().is_some() => {
                        let file = Known {
                            path: path.clone(),
                            opened_at: now,
                            is_favorite: true,
                        };
                        self.files.insert(0, file);
                    }
                    None => {}
                }
                if self.is_paused {
                    self.files.retain(|file| file.is_favorite);
                }
                self.trim();
            }
            LibraryEdit::Forget(path) => self.files.retain(|file| file.path != *path),
            LibraryEdit::Clear => self.files.retain(|file| file.is_favorite),
            LibraryEdit::Pause(is_paused) => {
                self.is_paused = *is_paused;
                if *is_paused {
                    self.files.retain(|file| file.is_favorite);
                }
            }
        }
    }

    fn trim(&mut self) {
        let mut left = [MAX_RECENT, MAX_FAVORITES];
        self.files.retain(|file| {
            let left = &mut left[usize::from(file.is_favorite)];
            let is_kept = *left > 0;
            *left = left.saturating_sub(1);
            is_kept
        });
    }
}

impl App {
    /// Запоминает открытый или записанный файл.
    pub(crate) fn note_file(&mut self, path: &Path) {
        self.shared.library.note(path, now());
    }

    pub(crate) fn edit_library(&mut self, edit: &LibraryEdit) {
        self.shared.library.change(edit, now());
    }

    /// Записывает список в фоне, если он изменился. После сбоя запись
    /// повторится при следующем изменении.
    pub(crate) fn remember_files(&mut self) {
        let Some(folder) = self.folder.clone() else {
            return;
        };
        if self.shared.is_storing_files || self.shared.stored_files == self.shared.library {
            return;
        }
        self.shared.stored_files = self.shared.library.clone();
        self.shared.is_storing_files = true;
        let (library, language) = (self.shared.library.clone(), self.window.language);
        let title = Phrase::new("Недавние файлы", "Recent files");
        self.shared.jobs.start(title, None, move || {
            let done = settings::store(&place(&folder), &library, language);
            Report::Library(done)
        });
    }
}

fn place(folder: &Path) -> PathBuf {
    folder.join("files.json")
}

fn now() -> u64 {
    let now = SystemTime::now().duration_since(UNIX_EPOCH);
    now.map_or(0, |now| now.as_secs())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names<'a>(files: impl Iterator<Item = &'a Known>) -> Vec<&'a str> {
        files.filter_map(|file| file.path.to_str()).collect()
    }

    #[test]
    fn favorites_outlive_recent_files() {
        let mut library = Library::default();
        library.note(Path::new("/a"), 1);
        library.change(&LibraryEdit::Favorite("/a".into(), true), 2);
        for number in 0..40 {
            library.note(Path::new(&format!("/{number}")), 3);
        }
        assert_eq!(names(library.favorites()), ["/a"]);
        assert_eq!(library.recent().count(), MAX_RECENT);
        assert_eq!(names(library.recent())[0], "/39");
        library.note(Path::new("/38"), 4);
        assert_eq!(names(library.recent())[..2], ["/38", "/39"]);
        library.change(&LibraryEdit::Pause(true), 5);
        library.note(Path::new("/new"), 6);
        assert_eq!(library.recent().count(), 0);
        assert!(library.is_favorite(Path::new("/a")));
    }
}
