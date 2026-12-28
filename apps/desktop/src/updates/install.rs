//! Устанавливаем только поверх своей штатной установки. Никаких путей из JSON.
#[cfg(unix)]
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use super::release::{Package, VERSION};

pub(super) fn target() -> Option<PathBuf> {
    let exe = std::env::current_exe().ok()?.canonicalize().ok()?;
    let bin = exe.parent()?;
    #[cfg(target_os = "macos")]
    {
        let app = bin.parent()?.parent()?;
        let home = PathBuf::from(std::env::var_os("HOME")?);
        if (app == Path::new("/Applications/RustOffice.app")
            || app == home.join("Applications/RustOffice.app"))
            && exe == app.join("Contents/MacOS/rustoffice-desktop")
        {
            return Some(app.into());
        }
    }
    #[cfg(target_os = "linux")]
    {
        let prefix = PathBuf::from(std::env::var_os("HOME")?).join(".local");
        if bin == prefix.join("bin") && prefix.join("share/rustoffice/installed.txt").is_file() {
            return Some(bin.into());
        }
    }
    #[cfg(windows)]
    {
        let app = PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("Programs/RustOffice");
        if bin == app.canonicalize().ok()? && bin.join("installed-by-rustoffice.txt").is_file() {
            return Some(app);
        }
    }
    None
}

#[cfg(unix)]
pub(super) fn apply(pkg: &Package, path: &Path, _: ro_i18n::Language) -> io::Result<()> {
    let dest = target().ok_or(io::ErrorKind::Unsupported)?;
    stage(pkg, path, &dest)
}

#[cfg(unix)]
pub(super) fn stage(pkg: &Package, path: &Path, dest: &Path) -> io::Result<()> {
    use super::download::{Progress, verified_copy};
    use std::os::unix::fs::DirBuilderExt;
    let parent = dest.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut random = [0; 8];
    getrandom::fill(&mut random).map_err(io::Error::other)?;
    let id = u64::from_ne_bytes(random);
    let work = parent.join(format!(".rustoffice-{id:x}"));
    let backup = parent.join(format!("RustOffice-{VERSION}-{id:x}.backup"));
    fs::DirBuilder::new().mode(0o700).create(&work)?;
    let run = || {
        let copy = work.join(&pkg.name);
        verified_copy(
            pkg,
            fs::File::open(path)?,
            fs::File::create_new(&copy)?,
            &Progress::default(),
        )
        .map_err(|_| io::ErrorKind::InvalidData)?;
        unpack(pkg, &copy, &work, dest, &backup)
    };
    let result = run();
    let _ = fs::remove_dir_all(&work);
    result
}

#[cfg(unix)]
fn run(command: &mut Command) -> io::Result<()> {
    if command.status()?.success() {
        Ok(())
    } else {
        Err(io::ErrorKind::InvalidData.into())
    }
}

#[cfg(target_os = "macos")]
fn unpack(pkg: &Package, copy: &Path, work: &Path, dest: &Path, backup: &Path) -> io::Result<()> {
    run(Command::new("/usr/bin/ditto")
        .args(["-x", "-k"])
        .arg(copy)
        .arg(work))?;
    let app = work.join("RustOffice.app");
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(&app))?;
    let plist = app.join("Contents/Info.plist");
    for (field, expected) in [
        ("CFBundleIdentifier", "ru.dubr1k.rustoffice"),
        ("CFBundleShortVersionString", pkg.version.as_str()),
    ] {
        let value = Command::new("/usr/bin/plutil")
            .args(["-extract", field, "raw", "-o", "-"])
            .arg(&plist)
            .output()?;
        if !value.status.success() || String::from_utf8_lossy(&value.stdout).trim() != expected {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    for file in ["rustoffice", "rustoffice-desktop", "rustoffice-mcp"] {
        // Тонкие Mach-O из CI. lipo на компьютере пользователя требует Xcode CLI.
        use std::io::Read;
        let mut header = [0; 8];
        fs::File::open(app.join("Contents/MacOS").join(file))?.read_exact(&mut header)?;
        let cpu = if cfg!(target_arch = "aarch64") { 12 } else { 7 };
        if header != [0xcf, 0xfa, 0xed, 0xfe, cpu, 0, 0, 1] {
            return Err(io::ErrorKind::InvalidData.into());
        }
    }
    replace(&app, dest, backup)
}

#[cfg(target_os = "macos")]
pub(super) fn replace(app: &Path, dest: &Path, backup: &Path) -> io::Result<()> {
    fs::rename(dest, backup)?;
    if let Err(error) = fs::rename(app, dest) {
        fs::rename(backup, dest)?;
        return Err(error);
    }
    Ok(())
}

#[cfg(target_os = "linux")]
fn unpack(pkg: &Package, copy: &Path, work: &Path, dest: &Path, backup: &Path) -> io::Result<()> {
    let name = pkg.name.trim_end_matches(".tar.gz");
    run(Command::new("/usr/bin/tar")
        .env_remove("TAR_OPTIONS")
        .args(["--no-same-owner", "-xzf"])
        .arg(copy)
        .arg("-C")
        .arg(work)
        .arg(format!("{name}/bin")))?;
    let bin = work.join(name).join("bin");
    let files = ["rustoffice", "rustoffice-mcp", "rustoffice-desktop"];
    let manifest = fs::read_to_string(
        dest.parent()
            .unwrap()
            .join("share/rustoffice/installed.txt"),
    )?;
    fs::create_dir(backup)?;
    for file in files {
        let old = dest.join(file);
        let new = bin.join(file);
        if !manifest.lines().any(|entry| Path::new(entry) == old)
            || old.is_symlink()
            || new.is_symlink()
            || !new.is_file()
        {
            return Err(io::ErrorKind::InvalidData.into());
        }
        fs::hard_link(old, backup.join(file))?;
    }
    for (index, file) in files.iter().enumerate() {
        if let Err(error) = fs::rename(bin.join(file), dest.join(file)) {
            for old in &files[..index] {
                fs::rename(backup.join(old), dest.join(old))?;
            }
            return Err(error);
        }
    }
    Ok(())
}

#[cfg(windows)]
pub(super) fn apply(pkg: &Package, path: &Path, language: ro_i18n::Language) -> io::Result<()> {
    use std::os::windows::process::CommandExt;
    let app = target().ok_or(io::ErrorKind::Unsupported)?;
    let system = std::env::var_os("SystemRoot").ok_or(io::ErrorKind::NotFound)?;
    Command::new(PathBuf::from(system).join("System32/WindowsPowerShell/v1.0/powershell.exe"))
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-Command",
            include_str!("windows.ps1"),
        ])
        .env("RO_WAIT", std::process::id().to_string())
        .env("RO_DEST", app)
        .env("RO_PACKAGE", path)
        .env("RO_HASH", &pkg.hash)
        .env("RO_VERSION", &pkg.version)
        .env("RO_LANGUAGE", language.tag())
        .env("RO_PREVIOUS", VERSION)
        .creation_flags(0x08000000)
        .spawn()?;
    Ok(())
}
