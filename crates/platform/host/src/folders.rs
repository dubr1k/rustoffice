use std::env;
use std::path::PathBuf;

/// Папка для черновиков и журнала операций. Документы в неё не попадают.
pub fn state_folder() -> Option<PathBuf> {
    let folder = |name: &str| {
        env::var_os(name)
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
    };
    if cfg!(target_os = "macos") {
        Some(folder("HOME")?.join("Library/Application Support/RustOffice"))
    } else if cfg!(windows) {
        Some(folder("LOCALAPPDATA")?.join("RustOffice"))
    } else {
        let state = folder("XDG_STATE_HOME").or_else(|| Some(folder("HOME")?.join(".local/state")));
        Some(state?.join("rustoffice"))
    }
}
