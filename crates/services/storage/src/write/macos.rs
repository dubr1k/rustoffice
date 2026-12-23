use std::path::Path;

use rustix::fs::{CWD, RenameFlags, renameat_with};
use rustix::io::Errno;

use crate::StorageError;

/// Единственным действием даёт проверенному файлу новое имя.
/// Возвращает false, если ОС или том не поддерживают запрет замены.
pub(super) fn try_move_new(source: &Path, target: &Path) -> Result<bool, StorageError> {
    match renameat_with(CWD, source, CWD, target, RenameFlags::NOREPLACE) {
        Ok(()) => Ok(true),
        Err(Errno::NOSYS | Errno::INVAL | Errno::NOTSUP | Errno::OPNOTSUPP) => Ok(false),
        Err(error) => Err(StorageError::io(target, error.into())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::temporary::{Access, Temporary};
    use std::{fs, os::unix::fs::symlink};

    #[test]
    fn exclusive_move_checks_the_name_at_the_time_of_rename() {
        let path = std::env::temp_dir().join("отчёт🙂.docx");
        let source = Temporary::write(&path, b"new", Access::Usual).unwrap();
        let other = Temporary::write(&path, b"other", Access::Usual).unwrap();
        let attempt = || try_move_new(source.path(), other.path());
        assert!(matches!(attempt(), Err(StorageError::Exists(_))));
        assert_eq!(fs::read(other.path()).unwrap(), b"other");
        fs::remove_file(other.path()).unwrap();
        symlink("missing-file", other.path()).unwrap();
        assert!(matches!(attempt(), Err(StorageError::Exists(_))));
        assert_eq!(
            fs::read_link(other.path()).unwrap(),
            Path::new("missing-file")
        );
        assert_eq!(fs::read(source.path()).unwrap(), b"new");
        fs::remove_file(other.path()).unwrap();
        assert!(attempt().unwrap());
        assert!(!source.path().exists());
        source.moved();
        assert_eq!(fs::read(other.path()).unwrap(), b"new");
    }
}
