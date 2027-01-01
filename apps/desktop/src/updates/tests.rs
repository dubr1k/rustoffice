use super::*;
use serde_json::json;
use std::env::consts::{ARCH, OS};
use std::fs;

#[path = "checksums.rs"]
mod checksums;

fn package() -> Package {
    Package {
        name: release::archive("0.10.0", OS, ARCH).unwrap(),
        version: "0.10.0".into(),
        size: 3,
        body: String::new(),
        hash: "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad".into(),
    }
}

#[test]
fn stable_numeric_versions_and_exact_assets_only() {
    let pkg = package();
    let sums = format!("{}  {}\n", pkg.hash, pkg.name);
    let mut data = checksums::fixture(&pkg, sums.as_bytes());
    let parse =
        |v: &serde_json::Value, current: &str| checksums::resolve(v, current, sums.as_bytes());
    let found = parse(&data, "0.9.9").unwrap().unwrap();
    assert_eq!(found.name, pkg.name);
    assert_eq!(found.authenticate(b"abc", b"bad"), Err(Failure::Invalid));
    for v in ["0.10.0", "0.11.0", "1.0.0"] {
        assert!(parse(&data, v).unwrap().is_none());
    }
    for field in ["draft", "prerelease"] {
        data[field] = json!(true);
        assert!(parse(&data, "0.9.9").unwrap().is_none());
        data[field] = json!(false);
    }
    for tag in ["v0.10.0/../x", "v0.10.0-rc1", "v00.10.0", "v1.2", "v+1.2.3"] {
        data["tag_name"] = json!(tag);
        assert!(parse(&data, "0.9.9").is_err());
    }
    data["tag_name"] = json!("v0.10.0");
    data["assets"][0]["size"] = json!(536870913);
    assert!(parse(&data, "0.9.9").is_err());
    data["assets"][0]["size"] = json!(3);
    data["assets"][0]["name"] = json!("foreign.zip");
    assert!(matches!(parse(&data, "0.9.9"), Err(Failure::Unsupported)));
}

#[test]
fn matches_ci_archive_names() {
    for (os, arch, name) in [
        ("macos", "aarch64", "RustOffice-1.0.2-macos-arm64.zip"),
        ("macos", "x86_64", "RustOffice-1.0.2-macos-x86_64.zip"),
        ("windows", "x86_64", "RustOffice-1.0.2-windows-x64.zip"),
        ("linux", "x86_64", "rustoffice-1.0.2-linux-x86_64.tar.gz"),
    ] {
        assert_eq!(release::archive("1.0.2", os, arch).unwrap(), name);
    }
    assert!(release::archive("1.0.2", "linux", "aarch64").is_err());
}

#[test]
fn corrupt_truncated_oversized_and_cancelled_downloads_are_rejected() {
    let progress = Progress::default();
    let copy =
        |input: &[u8]| download::verified_copy(&package(), input, std::io::sink(), &progress);
    assert!(copy(b"abc").is_ok());
    for bytes in ["a", "abcd", "abd"] {
        assert_eq!(copy(bytes.as_bytes()), Err(Failure::Invalid));
    }
    progress.cancel.store(true, Relaxed);
    assert_eq!(copy(b"abc"), Err(Failure::Cancelled));
}

#[test]
fn manual_never_polls_and_only_install_arms_on_exit() {
    let ctx = Context::default();
    let mut updates = Updates {
        supported: Some(true),
        ..Default::default()
    };
    assert_eq!(Mode::default(), Mode::Manual);
    assert!(!updates.tick(&ctx, Mode::Manual, None));
    assert!(updates.work.is_none());
    for mode in [Mode::Manual, Mode::Download, Mode::Install] {
        let (send, result) = mpsc::channel();
        updates.work = Some(Work {
            progress: Default::default(),
            result,
            size: Some(3),
        });
        send.send(Ok(State::Ready(package(), PathBuf::new())))
            .unwrap();
        assert!(updates.tick(&ctx, mode, None));
        assert_eq!(updates.install, mode == Mode::Install);
        updates.cancel();
        assert!(!updates.install);
        let encoded = serde_json::to_string(&mode).unwrap();
        assert_eq!(serde_json::from_str::<Mode>(&encoded).unwrap(), mode);
    }
}

#[test]
fn cache_is_verified_and_never_blindly_replaced() {
    let dir = std::env::temp_dir().join(format!("ro-update-cache-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let pkg = package();
    let path = dir.join(&pkg.name);
    fs::write(&path, "abc").unwrap();
    assert_eq!(
        download::fetch(&pkg, &dir, &Progress::default()).unwrap(),
        path
    );
    fs::write(&path, "bad").unwrap();
    assert_eq!(
        download::fetch(&pkg, &dir, &Progress::default()),
        Err(Failure::Invalid)
    );
    assert_eq!(fs::read(path).unwrap(), b"bad");
    fs::remove_dir_all(dir).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
fn failed_swap_restores_original() {
    let dir = std::env::temp_dir().join(format!("ro-update-rollback-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let old = dir.join("RustOffice.app");
    fs::create_dir(&old).unwrap();
    fs::write(old.join("marker"), "old").unwrap();
    assert!(install::replace(&dir.join("missing"), &old, &dir.join("backup")).is_err());
    assert_eq!(fs::read(old.join("marker")).unwrap(), b"old");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
#[ignore = "GitHub Releases"]
fn live_check() {
    download::check(VERSION, &Progress::default()).unwrap();
}

#[cfg(target_os = "macos")]
#[test]
#[ignore = "Установка последнего выпуска GitHub в отдельный каталог"]
fn live_update_in_temporary_folder() {
    let progress = Progress::default();
    let pkg = download::check("0.1.0", &progress).unwrap().unwrap();
    let dir = std::env::temp_dir().join(format!("ro-live-update-{}", std::process::id()));
    fs::create_dir(&dir).unwrap();
    let path = download::fetch(&pkg, &dir, &progress).unwrap();
    let app = dir.join("RustOffice.app");
    fs::create_dir(&app).unwrap();
    fs::write(app.join("marker"), "old").unwrap();
    install::stage(&pkg, &path, &app).unwrap();
    assert!(
        fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .any(|e| e.path().join("marker").is_file())
    );
    let output = std::process::Command::new(app.join("Contents/MacOS/rustoffice"))
        .arg("--version")
        .output()
        .unwrap();
    assert!(output.status.success());
    assert!(String::from_utf8_lossy(&output.stdout).contains(&pkg.version));
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn bundled_updates_show_only_latest_and_summarize_each_release() {
    let mut notes = notes::Notes::default();
    for (lang, first) in [
        (Language::Russian, "Первый тестовый выпуск"),
        (Language::English, "First test release"),
    ] {
        let journal = notes.journal(lang);
        assert_eq!(journal.version, VERSION);
        assert_eq!(journal.history[0].0, VERSION);
        assert!(!journal.blocks.is_empty());
        assert!(
            journal
                .history
                .iter()
                .all(|(_, caption)| !caption.is_empty()
                    && caption != lang.pick("Без описания", "No description"))
        );
        assert!(
            journal
                .blocks
                .iter()
                .all(|b| !b.text().contains("0.1.0") && !b.text().contains("summary:"))
        );
        assert!(journal.history.windows(2).all(
            |pair| release::number(&pair[0].0).unwrap() > release::number(&pair[1].0).unwrap()
        ));
        assert!(journal.history.last().unwrap().1.starts_with(first));
    }
}

#[test]
fn remote_updates_do_not_mix_releases_or_keep_stale_notes() {
    let mut notes = notes::Notes::default();
    let mut pkg = package();
    pkg.body =
        "<!-- changes -->\n## 0.10.0\n\n**New**\n\n## 0.9.9\n\nOld\n<!-- /changes -->".into();
    notes.set_latest(Some(&pkg));
    let journal = notes.journal(Language::English);
    assert_eq!(journal.version, "0.10.0");
    assert_eq!(journal.blocks.len(), 1);
    assert!(journal.blocks[0].inlines[0].style.bold);
    assert_eq!(journal.history[0].1, "New");
    assert_eq!(journal.history[1].0, VERSION);

    pkg.body = format!("- **{}**", "я".repeat(90));
    notes.set_latest(Some(&pkg));
    assert_eq!(
        notes.journal(Language::Russian).history[0].1,
        format!("{}…", "я".repeat(80))
    );

    pkg.body.clear();
    notes.set_latest(Some(&pkg));
    let journal = notes.journal(Language::English);
    assert!(journal.blocks.is_empty());
    assert_eq!(journal.history[0].1, "No description");
    notes.set_latest(None);
    assert_eq!(notes.journal(Language::English).history[0].0, VERSION);
}

#[cfg(target_os = "macos")]
#[path = "macos_update.rs"]
mod macos_update;
