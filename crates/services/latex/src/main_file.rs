//! Поиск главного файла для части проекта.

use std::fs;
use std::path::{Path, PathBuf};

use ro_latex::{contents, is_document};
use ro_storage::locate_beside;

use crate::{Desk, Tree, open, shelf};

/// На сколько папок вверх может лежать главный файл.
const ABOVE: usize = 3;
/// Записей в одной папке, которые просматриваются.
const ENTRIES: usize = 2000;
/// Проектов, которые открываются ради поиска.
const CANDIDATES: usize = 24;
/// Начало файла, в котором ищется класс документа.
const PROBE: usize = 16 * 1024;

/// Проект, частью которого служит файл. `None` — файл сам себе главный.
pub(crate) fn find(document: &Path, text: &str, desk: &Desk<'_>) -> Option<Tree> {
    let own = contents(text);
    if let Some(root) = &own.root
        && let Some(main) = named(document, root)
        && (desk.allows)(&main)
        && let Ok(Some(tree)) = open(&main, document, desk)
    {
        return Some(tree);
    }
    if own.has_class {
        return None;
    }
    let mut left = CANDIDATES;
    for folder in document.parent()?.ancestors().take(ABOVE + 1) {
        for main in documents(folder, desk) {
            if main == document {
                continue;
            }
            left = left.checked_sub(1)?;
            if let Ok(Some(tree)) = open(&main, document, desk) {
                return Some(tree);
            }
        }
        // Выше корня репозитория проекта быть не может.
        if fs::symlink_metadata(folder.join(".git")).is_ok() {
            break;
        }
    }
    None
}

/// Файл из строки `% !TEX root`. Он лежит в этой папке или выше.
fn named(document: &Path, root: &str) -> Option<PathBuf> {
    let mut folder = document.parent()?;
    let mut rest = root.trim().trim_start_matches("./");
    let mut left = ABOVE;
    while let Some(next) = rest.strip_prefix("../") {
        left = left.checked_sub(1)?;
        (folder, rest) = (folder.parent()?, next);
    }
    if rest.starts_with('/') || rest.contains(':') {
        return None;
    }
    locate_beside(&folder.join("main.tex"), rest, &["tex"]).ok()
}

/// Файлы с классом документа в этой папке.
fn documents(folder: &Path, desk: &Desk<'_>) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else {
        return Vec::new();
    };
    let files = entries.take(ENTRIES).flatten().filter(|entry| {
        // Ссылки файловой системы сюда не попадают.
        entry.file_type().is_ok_and(|kind| kind.is_file())
    });
    let mut files: Vec<PathBuf> = files
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|own| own == "tex"))
        .filter(|path| (desk.allows)(path))
        .collect();
    // Обычное имя главного файла проверяется первым.
    files.sort_by_key(|path| {
        (
            path.file_stem().is_none_or(|stem| stem != "main"),
            path.clone(),
        )
    });
    files.retain(|path| {
        let text = shelf::text(path, desk);
        text.is_ok_and(|text| is_document(&text.as_bytes()[..text.len().min(PROBE)]))
    });
    files
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    #[test]
    fn part_finds_its_main_file() {
        let folder = std::env::temp_dir().join(format!("ro-latex-{}", std::process::id()));
        fs::create_dir_all(folder.join("part")).unwrap();
        let folder = fs::canonicalize(&folder).unwrap();
        let write = |name: &str, text: &str| fs::write(folder.join(name), text).unwrap();
        write(
            "other.tex",
            "\\documentclass{article}\\begin{document}\\end{document}",
        );
        write(
            "paper.tex",
            "\\documentclass{article}\\begin{document}\\input{part/one}\\end{document}",
        );
        write("part/one.tex", "\\section{A}");
        let open = HashMap::from([(folder.join("part/one.tex"), "\\section{B}".to_owned())]);
        let desk = Desk {
            open: &open,
            allows: &|_| true,
        };
        let part = folder.join("part/one.tex");
        let tree = crate::load(&part, &desk).unwrap();
        assert_eq!(tree.main, folder.join("paper.tex"));
        assert_eq!(tree.path(tree.current), Some(part));
        // Несохранённый текст вкладки важнее файла.
        assert_eq!(tree.project.headings()[0].title, "B");
        fs::remove_dir_all(&folder).unwrap();
    }
}
