//! Проект LaTeX на диске.
//!
//! Файлы читаются только рядом с главным, по тем же правилам, что и рисунки
//! заметок: пути документа не выходят из его папки или репозитория, ссылки
//! файловой системы не открываются. Команды из документа не выполняются.

mod main_file;
mod shelf;

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use ro_latex::{Absent, Project, alone, project};

pub use shelf::Folder;

/// Правки, которых ещё нет на диске, и границы чтения.
pub struct Desk<'a> {
    /// Текст открытых файлов по их настоящим путям.
    pub open: &'a HashMap<PathBuf, String>,
    /// Можно ли читать этот файл.
    pub allows: &'a dyn Fn(&Path) -> bool,
}

/// Прочитанный проект.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tree {
    /// Главный файл. Пути проекта считаются от его папки.
    pub main: PathBuf,
    pub project: Project,
    /// Файл, с которого начали.
    pub current: usize,
}

impl Tree {
    /// Место файла проекта на диске.
    pub fn path(&self, file: usize) -> Option<PathBuf> {
        place(&self.main, &self.project.files.get(file)?.path)
    }
}

/// Место на диске для пути проекта: он считается от папки главного файла.
pub fn place(main: &Path, path: &str) -> Option<PathBuf> {
    let folder = main.parent()?.to_owned();
    Some(path.split('/').fold(folder, |place, part| match part {
        ".." => place.parent().map(Path::to_owned).unwrap_or(place),
        part => place.join(part),
    }))
}

/// Находит главный файл документа и читает весь проект.
pub fn load(document: &Path, desk: &Desk<'_>) -> Result<Tree, Absent> {
    let own = shelf::text(document, desk)?;
    if let Some(tree) = main_file::find(document, &own, desk) {
        return Ok(tree);
    }
    open(document, document, desk)?.ok_or(Absent::NotFound)
}

/// Файл, которого ещё нет на диске.
pub fn unsaved(name: &str, text: &str) -> Tree {
    Tree {
        main: PathBuf::from(name),
        project: alone(name, text),
        current: 0,
    }
}

/// Читает проект с этим главным файлом. `None` — документа в нём нет.
fn open(main: &Path, document: &Path, desk: &Desk<'_>) -> Result<Option<Tree>, Absent> {
    let folder = Folder::new(main, desk);
    let name = main.file_name().ok_or(Absent::NotFound)?;
    let project = project(&name.to_string_lossy(), &folder)?;
    let mut tree = Tree {
        main: main.to_owned(),
        project,
        current: 0,
    };
    let mut files = 0..tree.project.files.len();
    let current = files.find(|file| tree.path(*file).is_some_and(|path| path == document));
    Ok(current.map(|current| {
        tree.current = current;
        tree
    }))
}
