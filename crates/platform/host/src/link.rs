use std::ffi::OsStr;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

/// Открывает адрес программой, которую пользователь выбрал в системе.
///
/// Разрешены только веб-страницы и почта: ссылка из документа не должна
/// запускать файлы и другие программы.
pub fn open_link(address: &str) -> io::Result<()> {
    if !is_safe(address) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    start(address.as_ref())
}

/// Записи, которые можно отдать проигрывателю. Другие файлы не открываются.
const MEDIA: [&str; 10] = [
    "mp4", "m4v", "mov", "avi", "wmv", "webm", "mp3", "m4a", "wav", "wma",
];

/// Открывает звук или видео программой, которую пользователь выбрал в системе.
/// Содержимое файла проверяет вызывающий.
pub fn open_media(path: &Path) -> io::Result<()> {
    let extension = path.extension().and_then(OsStr::to_str);
    let is_known = extension.is_some_and(|own| MEDIA.contains(&own));
    if !is_known || !path.is_absolute() || !path.is_file() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    start(path.as_os_str())
}

/// Передаёт цель системе отдельным аргументом, без командной оболочки.
fn start(target: &OsStr) -> io::Result<()> {
    let (program, first) = if cfg!(target_os = "macos") {
        ("open", None)
    } else if cfg!(windows) {
        ("rundll32", Some("url.dll,FileProtocolHandler"))
    } else {
        ("xdg-open", None)
    };
    let mut child = Command::new(program)
        .args(first)
        .arg(target)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    // Иначе завершившийся процесс остался бы в таблице системы.
    std::thread::spawn(move || child.wait());
    Ok(())
}

/// Ведёт ли ссылка на веб-страницу или почтовый адрес.
pub fn is_safe(address: &str) -> bool {
    let lower = address.to_ascii_lowercase();
    let is_known = ["https://", "http://", "mailto:"]
        .iter()
        .any(|scheme| lower.len() > scheme.len() && lower.starts_with(scheme));
    let is_plain = |symbol: char| !symbol.is_control() && !symbol.is_whitespace() && symbol != '"';
    is_known && address.len() <= 2048 && address.chars().all(is_plain)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_recordings_are_given_to_a_player() {
        let folder = std::env::temp_dir();
        for name in ["нет.mp4", "script.sh", "program.exe", "без расширения"] {
            assert!(open_media(&folder.join(name)).is_err(), "{name}");
        }
        assert!(open_media(Path::new("clip.mp4")).is_err());
    }

    #[test]
    fn only_web_and_mail_are_opened() {
        assert!(is_safe("https://example.com/путь?a=1"));
        assert!(is_safe("MAILTO:a@example.com"));
        for address in [
            "file:///etc/passwd",
            "javascript:alert(1)",
            "/usr/bin/true",
            "https://",
            "https://a b",
            "https://a\"b",
            "--help",
        ] {
            assert!(!is_safe(address), "{address}");
            assert!(open_link(address).is_err());
        }
    }
}
