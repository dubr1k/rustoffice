//! Проверяем именно вывод программы. Профиль для ведущего не должен
//! появляться в отчёте проверки, при запуске службы или при ошибках.

use std::fs;
use std::net::TcpListener;
use std::path::PathBuf;
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use ro_relay::RelayProfile;

const RELAY: &str = env!("CARGO_BIN_EXE_rustoffice-relay");
const ENDPOINT: &str = "relay.example.org:7443";

struct Sandbox(PathBuf);

impl Sandbox {
    fn new() -> Self {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let path = std::env::temp_dir().join(format!("ro-relay-{}-{id}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn call(&self, arguments: &[&str]) -> Output {
        Command::new(RELAY)
            .current_dir(&self.0)
            .args(arguments)
            .args(["--config", "мой сервер.conf"])
            .output()
            .unwrap()
    }

    fn path(&self) -> PathBuf {
        self.0.join("мой сервер.conf")
    }

    fn profile(&self) -> String {
        let out = self.call(&["profile"]);
        assert!(out.status.success());
        assert!(out.stderr.is_empty());
        String::from_utf8(out.stdout).unwrap().trim_end().to_owned()
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn assert_private(output: &Output, code: &str) {
    let (_, secret) = code.split_once('#').unwrap();
    for stream in [&output.stdout, &output.stderr] {
        assert!(!String::from_utf8_lossy(stream).contains(secret));
    }
}

#[test]
fn creates_a_single_private_profile_and_never_overwrites_it() {
    let dir = Sandbox::new();
    let init = dir.call(&["init", "--public", ENDPOINT]);
    assert!(init.status.success());
    let code = dir.profile();
    let profile = RelayProfile::read(&code).unwrap();
    assert_eq!(profile.endpoint(), ENDPOINT);
    assert_private(&init, &code);
    let check = dir.call(&["check"]);
    assert!(check.status.success());
    let summary = String::from_utf8_lossy(&check.stdout);
    assert!(summary.contains("0.0.0.0:7443"));
    assert!(summary.contains(ENDPOINT));
    assert_private(&check, &code);

    let original = fs::read(dir.path()).unwrap();
    let again = dir.call(&["init", "--public", "new.example.org:7444"]);
    assert!(!again.status.success());
    assert_private(&again, &code);
    assert!(original == fs::read(dir.path()).unwrap());
    let another = Sandbox::new();
    assert!(
        another
            .call(&["init", "--public", ENDPOINT])
            .status
            .success()
    );
    assert!(another.profile() != code);
}

#[test]
fn checks_without_opening_a_port_and_reports_bind_errors_without_the_key() {
    let occupied = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = occupied.local_addr().unwrap().to_string();
    let dir = Sandbox::new();
    let init = dir.call(&["init", "--listen", &addr, "--public", ENDPOINT]);
    assert!(init.status.success());
    let check = dir.call(&["check"]);
    assert!(check.status.success());
    assert!(String::from_utf8_lossy(&check.stdout).contains(&addr));
    let failed = dir.call(&["serve"]);
    assert!(!failed.status.success());
    assert_private(&failed, &dir.profile());
}

#[test]
fn rejects_broken_inputs_without_creating_a_config_or_printing_secrets() {
    let dir = Sandbox::new();
    let bad: &[&[&str]] = &[
        &["init"],
        &["init", "--public", "broken"],
        &["init", "--public", "demo:0"],
        &["init", "--public", ENDPOINT, "--listen", "127.0.0.1:0"],
        &["init", "--public", ENDPOINT, "--public", ENDPOINT],
        &["init", "--public", ENDPOINT, "--config", "other"],
        &["check", "--public", ENDPOINT],
        &["serve", "--listen", "0.0.0.0:7443"],
        &["profile", "--extra", "secret"],
    ];
    for args in bad {
        let out = dir.call(args);
        assert!(!out.status.success(), "{args:?}");
        assert!(out.stdout.is_empty());
        assert!(!String::from_utf8_lossy(&out.stderr).contains("secret"));
    }
    assert!(dir.0.read_dir().unwrap().next().is_none());

    assert!(dir.call(&["init", "--public", ENDPOINT]).status.success());
    let profile = dir.profile();
    let original = fs::read_to_string(dir.path()).unwrap();
    for bad in [
        format!("{original}profile={profile}\n"),
        format!("{original}{}", "x".repeat(8192)),
        format!("profile={profile}"),
    ] {
        fs::write(dir.path(), bad).unwrap();
        for action in ["check", "profile"] {
            let out = dir.call(&[action]);
            assert!(!out.status.success());
            assert_private(&out, &profile);
        }
    }
}

#[cfg(unix)]
#[test]
fn enforces_private_permissions_and_rejects_symlinks() {
    use std::os::unix::fs::{PermissionsExt, symlink};

    let dir = Sandbox::new();
    assert!(dir.call(&["init", "--public", ENDPOINT]).status.success());
    let path = dir.path();
    let mode = fs::metadata(&path).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o600);
    let profile = dir.profile();
    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    let out = dir.call(&["profile"]);
    assert!(!out.status.success());
    assert_private(&out, &profile);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o400)).unwrap();
    assert!(dir.call(&["check"]).status.success());
    let original = dir.0.join("original");
    fs::rename(&path, &original).unwrap();
    symlink(original, path).unwrap();
    assert!(!dir.call(&["profile"]).status.success());
    assert!(!dir.call(&["init", "--public", ENDPOINT]).status.success());
}

#[test]
fn edits_keep_the_key_until_rotation_is_explicitly_confirmed() {
    let dir = Sandbox::new();
    assert!(
        dir.call(&["init", "--public", ENDPOINT, "--listen", "127.0.0.1:8800"])
            .status
            .success()
    );
    let first = dir.profile();
    let key = first.split_once('#').unwrap().1;
    let edit = dir.call(&["set", "--public", "new.example.org:443"]);
    assert!(edit.status.success());
    assert_private(&edit, &first);
    assert_eq!(dir.profile().split_once('#').unwrap().1, key);
    let status = dir.call(&["status"]);
    assert!(status.status.success());
    let text = String::from_utf8_lossy(&status.stdout);
    assert!(text.contains("new.example.org:443") && text.contains("127.0.0.1:8800"));
    assert_private(&status, &first);
    let saved = fs::read(dir.path()).unwrap();
    for args in [
        &["set"][..],
        &["set", "--listen", "bad"],
        &["rotate-key"],
        &["rotate-key", "--yes", "--yes"],
        &["restart", "--yes"],
        &["start"],
        &["stop", "--yes"],
    ] {
        let out = dir.call(args);
        assert!(!out.status.success());
        assert_private(&out, &first);
        assert!(saved == fs::read(dir.path()).unwrap());
    }
    let rotate = dir.call(&["rotate-key", "--yes"]);
    let after = dir.profile();
    assert!(rotate.status.success());
    assert_private(&rotate, &after);
    assert_private(&rotate, &first);
    assert!(after.split_once('#').unwrap().1 != key);
    assert_eq!(
        RelayProfile::read(&after).unwrap().endpoint(),
        "new.example.org:443"
    );
}

#[test]
fn tui_never_prints_a_secret_or_modifies_a_config_in_a_pipe() {
    let dir = Sandbox::new();
    assert!(dir.call(&["init", "--public", ENDPOINT]).status.success());
    let first = dir.profile();
    for action in ["tui", "setup"] {
        let output = dir.call(&[action, "--lang", "ru"]);
        assert!(!output.status.success());
        assert_private(&output, &first);
        assert!(output.stdout.is_empty());
        assert!(first == dir.profile());
    }
    let help = Command::new(RELAY).arg("--help").output().unwrap();
    assert!(help.status.success());
    let view = String::from_utf8(help.stdout).unwrap();
    for item in ["tui", "setup", "rotate-key", "probe", "status"] {
        assert!(view.contains(item));
    }
}

#[test]
fn language_works_before_or_after_help_version_and_without_a_command() {
    let run = |args: &[&str]| {
        let out = Command::new(RELAY)
            .env("LC_ALL", "en_US.UTF-8")
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success());
        String::from_utf8(out.stdout).unwrap()
    };
    let ru = run(&["--lang", "ru", "--help"]);
    let en = run(&["--help", "--lang", "en"]);
    assert!(ru.contains("Настройка") && en.contains("Configuration"));
    assert_eq!(ru, run(&["-h", "--lang", "ru"]));
    assert_eq!(ru, run(&["--lang", "ru"]));
    assert_eq!(en, run(&[]));
    assert_eq!(
        run(&["--lang", "en", "--version"]),
        run(&["--version", "--lang", "ru"])
    );
}

#[test]
fn localized_diagnostics_and_success_messages_leave_machine_output_unchanged() {
    let dir = Sandbox::new();
    let run = |args: &[&str], success: bool, ru: bool| {
        let out = dir.call(args);
        assert_eq!(out.status.success(), success);
        let text = String::from_utf8(if success { out.stdout } else { out.stderr }).unwrap();
        assert!(text.chars().any(|c| c.is_alphabetic()));
        assert_eq!(text.chars().any(|c| ('А'..='я').contains(&c)), ru);
    };
    run(&["check", "--lang", "ru"], false, true);
    run(&["--lang", "en", "check"], false, false);
    run(&["init", "--public", ENDPOINT, "--lang", "ru"], true, true);
    run(
        &["--lang", "en", "set", "--listen", "127.0.0.1:7654"],
        true,
        false,
    );
    for (lang, ru) in [("ru", true), ("en", false)] {
        run(&["set", "--listen", "invalid", "--lang", lang], false, ru);
        run(&["--lang", lang, "start"], false, ru);
        run(&["rotate-key", "--lang", lang], false, ru);
        run(&["--wrong", "--lang", lang], false, ru);
    }
    for action in ["check", "status", "profile"] {
        let ru = dir.call(&["--lang", "ru", action]);
        let en = dir.call(&[action, "--lang", "en"]);
        assert!(ru.status.success() && en.status.success());
        assert!(ru.stdout == en.stdout);
    }
}

#[test]
fn invalid_language_flags_cannot_change_configuration_or_expose_the_profile() {
    let dir = Sandbox::new();
    assert!(dir.call(&["init", "--public", ENDPOINT]).status.success());
    let original = dir.profile();
    for args in [
        &["--lang", "ru", "rotate-key", "--yes", "--lang", "en"][..],
        &["rotate-key", "--yes", "--lang", "fr"],
        &["profile", "--lang"],
        &["profile", "--lang", "ru", "--lang", "ru"],
        &["set", "--public", "--lang", "ru", "other.example:9000"],
        &["--lang", "--version"],
        &["--help", "--lang", "en", "--yes"],
    ] {
        let out = dir.call(args);
        assert!(!out.status.success());
        assert!(out.stdout.is_empty());
        assert_private(&out, &original);
        assert!(original == dir.profile());
    }
}
