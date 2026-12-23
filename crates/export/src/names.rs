//! Имена файлов, когда на каждую страницу нужен свой.

use std::path::{Path, PathBuf};

use crate::Exported;

/// Пути готовых файлов. Один файл получает имя `target`, у нескольких к нему
/// добавляется номер страницы: `Отчёт-02.png`.
pub fn paths(target: &Path, files: &[Exported]) -> Vec<PathBuf> {
    let last = files.iter().filter_map(|file| file.page).max().unwrap_or(1);
    let width = last.to_string().len();
    let stem = target.file_stem().unwrap_or_default().to_string_lossy();
    let extension = target.extension().unwrap_or_default().to_string_lossy();
    let name = |file: &Exported| match file.page {
        Some(page) if files.len() > 1 => {
            target.with_file_name(format!("{stem}-{page:0width$}.{extension}"))
        }
        _ => target.to_owned(),
    };
    files.iter().map(name).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pages_are_numbered_in_order() {
        let file = |page| Exported {
            page: Some(page),
            bytes: Vec::new(),
        };
        let target = Path::new("папка/План.v2.png");
        let several = paths(target, &[file(2), file(11)]);
        assert_eq!(several[0], Path::new("папка/План.v2-02.png"));
        assert_eq!(several[1], Path::new("папка/План.v2-11.png"));
        assert_eq!(paths(target, &[file(7)]), [target]);
    }
}
