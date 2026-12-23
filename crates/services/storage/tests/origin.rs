//! Копия документа и его новая версия сохраняют отметку Windows о файле из
//! интернета. Без неё Office открыл бы документ без защищённого просмотра
//! и без блокировки макросов.

use std::fs;
use std::path::PathBuf;

use ro_storage::{Fingerprint, StorageError, replace_from, write_copy};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ro-origin-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn copy_from_a_source_is_a_new_file() {
    let folder = Folder::new("copy");
    let source = folder.0.join("Счёт.docm");
    fs::write(&source, b"original").unwrap();
    let target = folder.0.join("Счёт, правка.docm");
    let stored = write_copy(&target, b"edited", &source).unwrap();
    assert_eq!(stored.revision, Fingerprint::of(b"edited"));
    assert_eq!(fs::read(&target).unwrap(), b"edited");
    assert_eq!(fs::read(&source).unwrap(), b"original");
    let again = write_copy(&target, b"other", &source);
    assert!(matches!(again, Err(StorageError::Exists(_))));
    // Исходник без отметки или уже удалённый не мешает записи.
    let gone = folder.0.join("нет.docm");
    let third = write_copy(&folder.0.join("третья.docm"), b"x", &gone).unwrap();
    assert!(!stored.origin_mark_dropped && !third.origin_mark_dropped);
}

#[test]
fn save_as_over_a_file_replaces_its_content() {
    let folder = Folder::new("save-as");
    let source = folder.0.join("Счёт.docm");
    let target = folder.0.join("Отчёт.docm");
    fs::write(&source, b"source").unwrap();
    fs::write(&target, b"target").unwrap();
    let stored = replace_from(
        &target,
        b"edited",
        &Fingerprint::of(b"target"),
        Some(&source),
    )
    .unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"edited");
    assert_eq!(fs::read(&source).unwrap(), b"source");
    assert!(!stored.origin_mark_dropped);
}

#[cfg(windows)]
mod windows {
    use super::Folder;
    use std::fs;
    use std::path::{Path, PathBuf};

    use ro_storage::{Fingerprint, replace, replace_from, write_copy, write_new};

    const MARK: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\nHostUrl=https://example.com/a.docm\r\n";

    fn stream(path: &Path) -> PathBuf {
        let mut name = path.as_os_str().to_owned();
        name.push(":Zone.Identifier");
        PathBuf::from(name)
    }

    /// NTFS хранит поток внутри файла, и он переезжает вместе с файлом. Wine и
    /// FAT так не умеют, там проверка ничего не докажет.
    fn streams_follow_the_file(folder: &Path) -> bool {
        let (from, to) = (folder.join("probe-a"), folder.join("probe-b"));
        let moved = fs::write(&from, b"x")
            .and_then(|()| fs::write(stream(&from), MARK))
            .and_then(|()| fs::rename(&from, &to))
            .and_then(|()| fs::read(stream(&to)));
        let _ = fs::remove_file(&to);
        if moved.is_err() {
            eprintln!("Файловая система не переносит потоки NTFS, проверка пропущена");
        }
        moved.is_ok()
    }

    #[test]
    fn saving_keeps_the_internet_mark() {
        let folder = Folder::new("replace");
        if !streams_follow_the_file(&folder.0) {
            return;
        }
        let target = folder.0.join("Отчёт.docm");
        fs::write(&target, b"old").unwrap();
        fs::write(stream(&target), MARK).unwrap();
        replace(&target, b"new", &Fingerprint::of(b"old")).unwrap();
        assert_eq!(fs::read(&target).unwrap(), b"new");
        assert_eq!(fs::read(stream(&target)).unwrap(), MARK);
    }

    /// «Сохранить как» поверх местного файла: содержимое пришло из интернета,
    /// значит и отметка должна быть от исходника.
    #[test]
    fn save_as_over_a_local_file_keeps_the_source_mark() {
        let folder = Folder::new("save-as-mark");
        if !streams_follow_the_file(&folder.0) {
            return;
        }
        let source = folder.0.join("Счёт.docm");
        let target = folder.0.join("Отчёт.docm");
        fs::write(&source, b"source").unwrap();
        fs::write(stream(&source), MARK).unwrap();
        fs::write(&target, b"local").unwrap();
        let expected = Fingerprint::of(b"local");
        let stored = replace_from(&target, b"edited", &expected, Some(&source)).unwrap();
        assert_eq!(fs::read(stream(&target)).unwrap(), MARK);
        assert!(!stored.origin_mark_dropped);
    }

    /// Огромный поток не читается целиком, а файл всё равно считается
    /// полученным из интернета.
    #[test]
    fn oversized_mark_becomes_the_internet_zone() {
        let folder = Folder::new("huge-mark");
        if !streams_follow_the_file(&folder.0) {
            return;
        }
        let source = folder.0.join("Счёт.docm");
        fs::write(&source, b"source").unwrap();
        fs::write(stream(&source), vec![b'x'; 70 * 1024]).unwrap();
        let copy = folder.0.join("Копия.docm");
        write_copy(&copy, b"edited", &source).unwrap();
        assert_eq!(
            fs::read(stream(&copy)).unwrap(),
            b"[ZoneTransfer]\r\nZoneId=3\r\n"
        );
    }

    #[test]
    fn copy_takes_the_mark_of_its_source() {
        let folder = Folder::new("mark");
        if !streams_follow_the_file(&folder.0) {
            return;
        }
        let source = folder.0.join("Отчёт.docm");
        fs::write(&source, b"old").unwrap();
        fs::write(stream(&source), MARK).unwrap();
        let copy = folder.0.join("Отчёт, правка.docm");
        write_copy(&copy, b"new", &source).unwrap();
        assert_eq!(fs::read(stream(&copy)).unwrap(), MARK);
        // Новый документ без исходника отметки не получает.
        let fresh = folder.0.join("Новый.docx");
        write_new(&fresh, b"new").unwrap();
        assert!(fs::read(stream(&fresh)).is_err());
        // Файлы без отметки остаются без неё и после замены.
        replace(&fresh, b"newer", &Fingerprint::of(b"new")).unwrap();
        assert!(fs::read(stream(&fresh)).is_err());
    }
}
