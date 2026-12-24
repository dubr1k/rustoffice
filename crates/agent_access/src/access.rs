//! Папки, в которых агенту разрешено читать и писать.

use std::fs;
use std::path::{Component, Path, PathBuf};

use ro_commands::ErrorCode;
use ro_i18n::tr;
use ro_storage::StorageError;

use crate::Failure;

/// Границы доступа. Задаются при запуске, запрос не может их расширить.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Access {
    /// `None` — границы задаёт вызывающая среда.
    folders: Option<Folders>,
    /// От какой папки отсчитываются относительные пути.
    base: PathBuf,
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Folders {
    read: Vec<PathBuf>,
    write: Vec<PathBuf>,
}

impl Access {
    /// Права пользователя, запустившего команду. Подходит для CLI.
    pub fn unrestricted(base: &Path) -> Self {
        Self {
            folders: None,
            base: base.to_owned(),
        }
    }

    /// Доступ только к открытой вкладке, без чтения и записи файлов.
    pub fn no_files(base: &Path) -> Self {
        Self {
            folders: Some(Folders {
                read: vec![],
                write: vec![],
            }),
            base: base.to_owned(),
        }
    }

    /// Только указанные папки. Записанные копии можно читать. Относительные
    /// пути отсчитываются от первой папки: рабочую папку сервера выбирает не
    /// пользователь.
    pub fn limited(read: &[PathBuf], write: &[PathBuf]) -> Result<Self, Failure> {
        let real = |folders: &[PathBuf]| -> Result<Vec<PathBuf>, Failure> {
            let real = folders.iter().map(|folder| {
                let path = fs::canonicalize(folder).map_err(|_| missing(folder))?;
                if path.is_dir() {
                    Ok(path)
                } else {
                    Err(missing(folder))
                }
            });
            real.collect()
        };
        let (read, write) = (real(read)?, real(write)?);
        let base = read.first().or(write.first());
        let base = base.cloned().ok_or_else(|| {
            Failure::invalid(
                "не задана ни одна доступная папка",
                "no accessible folder is set",
            )
        })?;
        Ok(Self {
            folders: Some(Folders { read, write }),
            base,
        })
    }

    /// Отсчитывает относительные пути от `base`, а не от первой папки.
    pub fn relative_to(self, base: &Path) -> Self {
        Self {
            base: base.to_owned(),
            ..self
        }
    }

    /// Разрешённые папки: для чтения и для записи.
    /// Папка, от которой отсчитываются относительные пути.
    pub(crate) fn base(&self) -> &Path {
        &self.base
    }

    pub fn folders(&self) -> Option<(&[PathBuf], &[PathBuf])> {
        let folders = self.folders.as_ref()?;
        Some((&folders.read, &folders.write))
    }

    /// Настоящий путь к файлу для чтения. Ссылка за границу отклоняется.
    pub fn readable(&self, path: &str) -> Result<PathBuf, Failure> {
        let wanted = self.absolute(path)?;
        let (real, rest) = nearest(&wanted);
        let allowed = self.folders.as_ref().is_none_or(|folders| {
            let mut known = folders.read.iter().chain(&folders.write);
            known.any(|folder| real.starts_with(folder))
        });
        // Сведения о том, есть ли файл за границей, тоже не выдаются.
        if !allowed || !rest.iter().all(|part| is_plain(part)) {
            return Err(denied(path));
        }
        if rest.is_empty() {
            Ok(real)
        } else {
            Err(missing(Path::new(path)))
        }
    }

    /// Путь новой копии. Недостающие папки создаёт [`Access::create_folder`].
    pub fn writable(&self, path: &str) -> Result<PathBuf, Failure> {
        let wanted = self.absolute(path)?;
        let (mut real, rest) = nearest(&wanted);
        let inside = |folder: &PathBuf| {
            // Сама папка файлом быть не может.
            real.starts_with(folder) && (&real != folder || !rest.is_empty())
        };
        let folders = self.folders.as_ref();
        if !folders.is_none_or(|folders| folders.write.iter().any(inside))
            || !rest.iter().all(|part| is_plain(part))
        {
            return Err(denied(path));
        }
        if let Some(part) = rest.iter().find(|part| !is_file_name(part)) {
            return Err(unusable(part));
        }
        real.extend(rest);
        Ok(real)
    }

    /// Создаёт папку для проверенного пути.
    pub fn create_folder(&self, target: &Path) -> Result<(), Failure> {
        let folder = target.parent().unwrap_or(target);
        let created = fs::create_dir_all(folder);
        created.map_err(|source| {
            StorageError::Io {
                path: folder.to_owned(),
                source,
            }
            .into()
        })
    }

    /// Отпечаток области доступа: ключ операции действует только в ней.
    pub(crate) fn scope(&self) -> Vec<u8> {
        let folders = self.folders.as_ref().map(|folders| &folders.write);
        let mut names: Vec<_> = folders.into_iter().flatten().collect();
        names.sort();
        let names = names.iter().flat_map(|name| {
            let text = name.to_string_lossy().into_owned();
            text.into_bytes().into_iter().chain([0])
        });
        names.collect()
    }

    fn absolute(&self, path: &str) -> Result<PathBuf, Failure> {
        if path.trim().is_empty() || path.contains('\0') {
            return Err(Failure::invalid("путь не указан", "the path is missing"));
        }
        Ok(self.base.join(path))
    }
}

/// Обычное имя, а не переход к другой папке.
fn is_plain(part: &Path) -> bool {
    matches!(part.components().next(), Some(Component::Normal(_)))
}

/// Имя, которое система создаст как обычный файл или папку.
fn is_file_name(part: &Path) -> bool {
    !cfg!(windows) || part.to_str().is_some_and(is_windows_name)
}

/// В Windows двоеточие открывает поток NTFS внутри файла, имена устройств
/// вроде `NUL` ведут не в файл, а точку и пробел в конце Проводник
/// отбрасывает: такой файл потом не удалить обычным способом.
fn is_windows_name(name: &str) -> bool {
    let forbidden = |symbol: char| symbol < ' ' || "<>:\"/\\|?*".contains(symbol);
    if name.is_empty() || name.ends_with(['.', ' ']) || name.contains(forbidden) {
        return false;
    }
    let stem = name
        .split('.')
        .next()
        .unwrap_or(name)
        .trim_end()
        .to_uppercase();
    let device = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"].contains(&stem.as_str());
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix).is_some_and(|rest| {
            let mut digits = rest.chars();
            let digit = digits
                .next()
                .is_some_and(|d| d.is_ascii_digit() || "¹²³".contains(d));
            digit && digits.next().is_none()
        })
    };
    !(device || numbered("COM") || numbered("LPT"))
}

/// Ближайший существующий предок без ссылок и оставшиеся части пути.
fn nearest(path: &Path) -> (PathBuf, Vec<PathBuf>) {
    let mut rest = Vec::new();
    let mut current = path.to_owned();
    loop {
        // Ссылка в никуда существует сама по себе, создавать под ней нельзя.
        let dangling = fs::symlink_metadata(&current).is_ok() && !current.exists();
        if !dangling && let Ok(real) = fs::canonicalize(&current) {
            rest.reverse();
            return (real, rest);
        }
        let last = match current.components().next_back() {
            Some(Component::Normal(name)) if !dangling => PathBuf::from(name),
            Some(part) => PathBuf::from("..").join(part),
            None => {
                rest.reverse();
                return (current, rest);
            }
        };
        rest.push(last);
        if !current.pop() {
            rest.reverse();
            return (current, rest);
        }
    }
}

fn denied(path: &str) -> Failure {
    Failure::with(ErrorCode::AccessDenied, |language| {
        tr!(
            language,
            "путь вне разрешённых папок: {path}. Доступ к папке открывает пользователь",
            "the path is outside the allowed folders: {path}. The user decides whether to allow the folder"
        )
    })
}

fn unusable(part: &Path) -> Failure {
    let name = part.to_string_lossy();
    Failure::with(ErrorCode::InvalidRequest, |language| {
        tr!(
            language,
            "имя «{name}» нельзя использовать в Windows: выберите имя без двоеточия, без точки или пробела в конце и не имя устройства",
            "the name “{name}” cannot be used on Windows: choose a name without a colon, without a trailing dot or space, and not a device name"
        )
    })
}

fn missing(path: &Path) -> Failure {
    StorageError::NotFound(path.to_owned()).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Self {
            let name = format!("ro-access-{}-{name}", std::process::id());
            let path = std::env::temp_dir().join(name);
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(path.join("in")).unwrap();
            fs::create_dir_all(path.join("out")).unwrap();
            fs::write(path.join("in/a.md"), "a").unwrap();
            fs::write(path.join("secret.md"), "s").unwrap();
            Self(fs::canonicalize(path).unwrap())
        }

        fn access(&self) -> Access {
            Access::limited(&[self.0.join("in")], &[self.0.join("out")]).unwrap()
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn code<T>(outcome: Result<T, Failure>) -> Option<ErrorCode> {
        outcome.err().map(|failure| failure.code)
    }

    #[test]
    fn paths_stay_inside() {
        let folder = Folder::new("inside");
        let access = folder.access();
        // В Windows после canonicalize путь начинается с \\?\, где косая черта
        // не разделяет папки. Поэтому части пути добавляются по одной.
        let text = |path: &str| {
            let full = path
                .split('/')
                .fold(folder.0.clone(), |all, part| all.join(part));
            full.to_string_lossy().into_owned()
        };
        assert_eq!(
            access.readable("a.md").unwrap(),
            folder.0.join("in").join("a.md")
        );
        assert!(access.readable(&text("in/a.md")).is_ok());
        let denied = Some(ErrorCode::AccessDenied);
        for wrong in [
            "../secret.md",
            "../нет.md",
            "/etc/passwd",
            "sub/../../secret.md",
        ] {
            assert_eq!(code(access.readable(wrong)), denied, "{wrong}");
            assert_eq!(code(access.writable(wrong)), denied, "{wrong}");
        }
        assert_eq!(code(access.readable("b.md")), Some(ErrorCode::NotFound));
        // Папка чтения не становится папкой записи.
        assert_eq!(code(access.writable("b.md")), denied);
        let target = access.writable(&text("out/new/b.md")).unwrap();
        access.create_folder(&target).unwrap();
        fs::write(&target, "b").unwrap();
        assert_eq!(access.readable(&text("out/new/b.md")).unwrap(), target);
        assert_eq!(code(access.writable(&text("out"))), denied);
        assert_eq!(code(access.writable(&text("out/x/../../in/b.md"))), denied);
        assert_eq!(code(access.readable("")), Some(ErrorCode::InvalidRequest));
    }

    #[cfg(unix)]
    #[test]
    fn links_do_not_lead_outside() {
        use std::os::unix::fs::symlink;
        let folder = Folder::new("links");
        let access = folder.access();
        let path = |name: &str| folder.0.join(name);
        symlink(path("secret.md"), path("in/link.md")).unwrap();
        symlink(&folder.0, path("in/up")).unwrap();
        symlink(&folder.0, path("out/up")).unwrap();
        symlink(path("future.md"), path("out/dangling.md")).unwrap();
        symlink(path("in/a.md"), path("in/good.md")).unwrap();
        let text = |name: &str| path(name).to_string_lossy().into_owned();
        let denied = Some(ErrorCode::AccessDenied);
        assert_eq!(code(access.readable("link.md")), denied);
        assert_eq!(code(access.readable("up/secret.md")), denied);
        assert_eq!(code(access.writable(&text("out/up/new.md"))), denied);
        assert_eq!(code(access.writable(&text("out/dangling.md"))), denied);
        assert_eq!(code(access.writable(&text("out/dangling.md/x"))), denied);
        assert_eq!(access.readable("good.md").unwrap(), path("in/a.md"));
    }

    #[test]
    fn windows_names_are_checked_on_every_system() {
        for name in [
            "NUL",
            "nul.docx",
            "COM1.xlsx",
            "lpt¹",
            "CON ",
            "Отчёт.docx:поток",
            "a.md.",
            "a?.md",
            "a/b",
            "",
            "NUL .txt",
        ] {
            assert!(!is_windows_name(name), "{name}");
        }
        for name in [
            "Отчёт за март.docx",
            "CONSOLE.md",
            "COM10.md",
            "nul-1.md",
            ".hidden",
        ] {
            assert!(is_windows_name(name), "{name}");
        }
    }

    #[cfg(windows)]
    #[test]
    fn windows_names_are_plain_files() {
        let folder = Folder::new("names");
        let access = folder.access();
        let out = |name: &str| {
            folder
                .0
                .join("out")
                .join(name)
                .to_string_lossy()
                .into_owned()
        };
        let invalid = Some(ErrorCode::InvalidRequest);
        for name in [
            "NUL",
            "nul.docx",
            "COM1.xlsx",
            "lpt¹",
            "CON ",
            "Отчёт.docx:поток",
            "a.md.",
            "a?.md",
        ] {
            assert_eq!(code(access.writable(&out(name))), invalid, "{name}");
        }
        for name in ["Отчёт за март.docx", "CONSOLE.md", "COM10.md", "nul-1.md"] {
            assert!(access.writable(&out(name)).is_ok(), "{name}");
        }
    }

    #[test]
    fn folders_are_checked_at_start() {
        let nowhere = PathBuf::from("/нет/такой/папки");
        assert_eq!(
            code(Access::limited(&[nowhere], &[])),
            Some(ErrorCode::NotFound)
        );
        assert!(Access::limited(&[], &[]).is_err());
    }
}
