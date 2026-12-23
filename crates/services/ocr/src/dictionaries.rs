//! Tesseract использует один каталог языков на вызов. Сначала пробуем
//! системный набор целиком, запасной нужен только для русских и английских
//! документов в локальной сборке macOS.

use std::path::{Path, PathBuf};

use crate::OcrError;

const INCLUDED: [&str; 2] = ["rus", "eng"];

pub(crate) struct Dictionaries {
    installed: Vec<String>,
    extra: Option<PathBuf>,
}

impl Dictionaries {
    pub fn new(installed: Vec<String>) -> Self {
        #[cfg(target_os = "macos")]
        let extra = if std::env::var_os("TESSDATA_PREFIX").is_some() {
            None
        } else {
            std::env::current_exe().ok().and_then(|exe| bundled(&exe))
        };
        #[cfg(not(target_os = "macos"))]
        let extra = None;
        Self { installed, extra }
    }

    pub fn names(self) -> Vec<String> {
        let mut names = self.installed;
        if self.extra.is_some() {
            for name in INCLUDED {
                if !names.iter().any(|known| known == name) {
                    names.push(name.into());
                }
            }
        }
        names
    }

    /// None оставляет окружение Tesseract без изменений.
    pub fn select(&self, languages: &str) -> Result<Option<&Path>, OcrError> {
        let mut requested = languages.split('+');
        let Some(missing) =
            requested.find(|name| !self.installed.iter().any(|known| known == name))
        else {
            return Ok(None);
        };
        if let Some(extra) = &self.extra
            && languages.split('+').all(|name| INCLUDED.contains(&name))
        {
            return Ok(Some(extra));
        }
        Err(OcrError::MissingLanguage {
            wanted: missing.into(),
            installed: self.installed.clone(),
        })
    }
}

#[cfg(target_os = "macos")]
fn bundled(exe: &Path) -> Option<PathBuf> {
    // В macOS current_exe может вернуть ссылку из bin рядом с пакетом.
    resources(&exe.canonicalize().ok()?, Path::is_file)
}

/// Ищем данные только рядом с исполняемым файлом пакета. Текущий каталог
/// и папка открытого документа в поиске не участвуют.
#[cfg(any(target_os = "macos", test))]
fn resources(exe: &Path, exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let bin = exe.parent()?;
    let contents = bin.parent()?;
    if !bin.ends_with("Contents/MacOS") || contents.parent()?.extension()? != "app" {
        return None;
    }
    let data = contents.join("Resources/tessdata");
    let required = ["eng.traineddata", "rus.traineddata", "configs/tsv"];
    required
        .iter()
        .all(|file| exists(&data.join(file)))
        .then_some(data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_one_directory_per_request() {
        let local = PathBuf::from("/office/tessdata");
        let data = Dictionaries {
            installed: vec!["eng".into(), "deu".into()],
            extra: Some(local.clone()),
        };
        assert_eq!(data.select("eng").unwrap(), None);
        assert_eq!(data.select("eng+deu").unwrap(), None);
        assert_eq!(data.select("rus+eng").unwrap(), Some(local.as_path()));
        assert!(
            matches!(data.select("rus+deu"), Err(OcrError::MissingLanguage { wanted, .. }) if wanted == "rus")
        );
        assert_eq!(data.names(), ["eng", "deu", "rus"]);
    }

    #[test]
    #[cfg(target_os = "macos")]
    fn cli_symlink_uses_the_same_bundle_as_the_window() {
        use std::{fs, os::unix::fs::symlink};

        let root = std::env::temp_dir().join(format!("ro-bundle-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let base = root.join("RustOffice.app/Contents");
        let exe = base.join("MacOS/rustoffice");
        let data = base.join("Resources/tessdata");
        fs::create_dir_all(base.join("MacOS")).unwrap();
        fs::create_dir_all(data.join("configs")).unwrap();
        fs::write(&exe, []).unwrap();
        for file in ["eng.traineddata", "rus.traineddata", "configs/tsv"] {
            fs::write(data.join(file), []).unwrap();
        }
        let link = root.join("rustoffice");
        symlink("RustOffice.app/Contents/MacOS/rustoffice", &link).unwrap();
        let found = bundled(&link);
        let wanted = bundled(&exe);
        fs::remove_dir_all(&root).unwrap();
        assert!(wanted.is_some());
        assert_eq!(found, wanted);
    }

    #[test]
    fn only_a_complete_application_bundle_supplies_data() {
        let base = Path::new("/Applications/RustOffice by dubr1k.app/Contents");
        let exe = base.join("MacOS/rustoffice");
        let available = |_: &Path| true;
        assert_eq!(
            resources(&exe, available),
            Some(base.join("Resources/tessdata"))
        );
        assert!(resources(&exe, |path| !path.ends_with("configs/tsv")).is_none());
        assert!(resources(&exe, |path| !path.ends_with("rus.traineddata")).is_none());
        assert!(resources(Path::new("/tmp/MacOS/rustoffice"), available).is_none());
        assert!(resources(Path::new("/tmp/config/Contents/MacOS/tool"), available).is_none());
    }
}
