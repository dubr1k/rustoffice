//! Локальная приёмка этапа установки после получения пакета.
//! RO_PREVIOUS_APP и RO_CURRENT_APP — пути к двум разным сборкам RustOffice.
//! На Mac выполните `cargo test --offline -p ro-desktop --lib macos_update -- --ignored`.
//! Ответ GitHub и список сумм моделируем для реального архива. Сетевых запросов нет.

use std::env::{self, consts::ARCH};
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::{DirBuilderExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::recovery::profile::{check_profile, prepare_profile};
use crate::updates::{Package, VERSION, install, release};

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        let path = env::temp_dir().join(format!("ro-update-{:x}", getrandom::u64().unwrap()));
        fs::DirBuilder::new().mode(0o700).create(&path).unwrap();
        Self(path.canonicalize().unwrap())
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(cmd: &mut Command) {
    assert!(cmd.status().unwrap().success(), "{cmd:?}");
}

fn check_bundle(app: &Path, expected: &Path) {
    run(Command::new("/usr/bin/diff")
        .args(["-r", "-q"])
        .arg(expected)
        .arg(app));
    for exe in ["rustoffice", "rustoffice-desktop", "rustoffice-mcp"] {
        let path = app.join("Contents/MacOS").join(exe);
        let mode = fs::metadata(path).unwrap().permissions().mode();
        assert_ne!(mode & 0o100, 0, "{exe}");
    }
    run(Command::new("/usr/bin/codesign")
        .args(["--verify", "--deep", "--strict"])
        .arg(app));
}

fn package(path: &Path) -> Package {
    let output = Command::new("/usr/bin/shasum")
        .args(["-a", "256"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success());
    Package {
        name: release::archive(VERSION, "macos", ARCH).unwrap(),
        version: VERSION.into(),
        size: fs::metadata(path).unwrap().len(),
        hash: String::from_utf8(output.stdout)
            .unwrap()
            .split_whitespace()
            .next()
            .unwrap()
            .into(),
        body: String::new(),
    }
}

#[test]
#[ignore = "Две локальные сборки для Mac, RO_PREVIOUS_APP и RO_CURRENT_APP"]
fn install_and_rollback_preserve_drafts() {
    let previous = PathBuf::from(env::var_os("RO_PREVIOUS_APP").expect("RO_PREVIOUS_APP"));
    let current = PathBuf::from(env::var_os("RO_CURRENT_APP").expect("RO_CURRENT_APP"));
    let exe = "Contents/MacOS/rustoffice-desktop";
    assert_eq!(
        Command::new("/usr/bin/cmp")
            .arg("-s")
            .arg(previous.join(exe))
            .arg(current.join(exe))
            .status()
            .unwrap()
            .code(),
        Some(1),
        "Нужны разные сборки"
    );
    let temp = Sandbox::new();
    let apps = temp.0.join("Applications");
    let app = apps.join("RustOffice.app");
    let profile = temp.0.join("Library/Application Support/RustOffice");
    let docs = temp.0.join("Documents");
    let cache = profile.join("updates");
    fs::create_dir(&apps).unwrap();
    fs::create_dir_all(&cache).unwrap();
    run(Command::new("/usr/bin/ditto").arg(&previous).arg(&app));
    check_bundle(&app, &previous);
    prepare_profile(&profile, &docs);

    let candidate = temp.0.join("RustOffice.app");
    run(Command::new("/usr/bin/ditto").arg(&current).arg(&candidate));
    let zip = cache.join(release::archive(VERSION, "macos", ARCH).unwrap());
    let archive = |path: &Path| {
        run(Command::new("/usr/bin/ditto")
            .args(["-c", "-k", "--keepParent"])
            .arg(&candidate)
            .arg(path))
    };
    archive(&zip);
    let pkg = super::checksums::from_previous(&package(&zip), "0.1.3");
    let intact = || {
        assert_eq!(fs::read_dir(&apps).unwrap().count(), 1);
        check_bundle(&app, &previous);
        check_profile(&profile, &docs);
    };
    let reject = |package: &Package, path: &Path| {
        assert_eq!(
            install::stage(package, path, &app).unwrap_err().kind(),
            ErrorKind::InvalidData
        );
        intact();
    };

    // Обрыв и повреждение скачанного архива, в том числе при верном размере.
    let bad = cache.join("bad.zip");
    fs::write(&bad, b"PK").unwrap();
    reject(&pkg, &bad);
    eprintln!("Ожидается отказ ditto на обрезанном ZIP.");
    reject(&package(&bad), &bad);
    reject(
        &Package {
            hash: "0".repeat(64),
            ..pkg.clone()
        },
        &zip,
    );
    reject(
        &Package {
            version: "9999.0.0".into(),
            ..pkg.clone()
        },
        &zip,
    );
    // Даже при совпавшей сумме ZIP нарушенная подпись приложения блокирует замену.
    let file = candidate.join("Contents/Resources/NOTICE");
    assert!(file.canonicalize().unwrap().starts_with(&candidate));
    fs::remove_file(file).unwrap();
    let damaged = cache.join("damaged.zip");
    archive(&damaged);
    eprintln!("Ожидается отказ codesign на пакете с удалённым ресурсом.");
    reject(&package(&damaged), &damaged);

    // Между двумя переименованиями новая копия исчезла. Установщик возвращает старую.
    let spare = apps.join("spare.backup");
    let error = install::replace(&apps.join("missing"), &app, &spare).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::NotFound);
    intact();

    install::stage(&pkg, &zip, &app).unwrap();
    assert_eq!(fs::read_dir(&apps).unwrap().count(), 2);
    let backup = fs::read_dir(&apps)
        .unwrap()
        .map(|item| item.unwrap().path())
        .find(|path| path.extension().is_some_and(|ext| ext == "backup"))
        .unwrap();
    assert!(
        backup
            .file_name()
            .unwrap()
            .to_string_lossy()
            .starts_with(&format!("RustOffice-{VERSION}-"))
    );
    check_bundle(&app, &current);
    check_bundle(&backup, &previous);
    check_profile(&profile, &docs);

    // Возврат из резервной копии с сохранением только что установленной сборки.
    install::replace(&backup, &app, &spare).unwrap();
    check_bundle(&app, &previous);
    check_bundle(&spare, &current);
    assert!(!backup.exists());
    assert_eq!(package(&zip).hash, pkg.hash);
    check_profile(&profile, &docs);
}
