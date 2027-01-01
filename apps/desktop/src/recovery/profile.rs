//! Один и тот же синтетический профиль для проверки смены пакета и аварийного выхода.
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use ro_documents::{OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_shell::{Recovery, Window, actions, load};
use ro_storage::Versions;

use crate::settings::Settings;
const RU: Language = Language::Russian;
const MARK: &str = "Update014";

fn settings() -> Settings {
    Settings {
        language: Some("ru".into()),
        author: "Тест".into(),
        ocr: "rus".into(),
        ..Settings::default()
    }
}

pub(crate) fn prepare_profile(profile: &Path, docs: &Path) -> Window {
    fs::create_dir(docs).unwrap();
    settings().save(profile, RU).unwrap();
    let versions = Versions::open(&profile.join("versions")).unwrap();
    let recovery = Recovery::open(&profile.join("drafts")).unwrap();
    let mut window = Window::new(RU);
    for (name, original) in ro_fixtures::report(RU) {
        let path = docs.join(name);
        fs::write(&path, &original).unwrap();
        assert!(
            versions
                .add(&path, &original, Some("До обновления"))
                .unwrap()
        );
        let file = load(&path, &OpenOptions::default(), RU).unwrap();
        let id = window.open(file.name, Some(file.source), file.document);
        let tab = window.tab_mut(id).unwrap();
        if let OpenDocument::Pdf(opened) = &mut tab.document {
            use ro_pdf::{AnnotationKind, Rect};
            let note = opened
                .session
                .model()
                .annotate(
                    0,
                    AnnotationKind::Note,
                    Rect::new(10., 10., 20., 20.),
                    MARK,
                    "Тест",
                )
                .unwrap();
            opened.session.commit(note).unwrap();
        } else {
            actions::paste(&mut tab.document, MARK, RU).unwrap();
        }
        recovery.write(recovery.plan(tab).unwrap(), RU).unwrap();
    }
    window
}

pub(crate) fn check_profile(profile: &Path, docs: &Path) {
    assert_eq!(Settings::load(profile), settings());
    let versions = Versions::open(&profile.join("versions")).unwrap();
    let recovery = Recovery::open(&profile.join("drafts")).unwrap();
    let drafts = recovery.found();
    assert_eq!(drafts.len(), 5);
    for (name, original) in ro_fixtures::report(RU) {
        let path = docs.join(name);
        assert_eq!(fs::read(&path).unwrap(), original);
        let history = versions.list(&path);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].name.as_deref(), Some("До обновления"));
        assert_eq!(versions.load(&path, &history[0]).unwrap(), original);
        let draft = drafts
            .iter()
            .find(|d| d.source.as_ref() == Some(&path))
            .unwrap();
        let (_, document) = recovery
            .restore(draft, &OpenOptions::default(), RU)
            .unwrap();
        assert!(document.is_dirty());
        check_marker(&document, name);
    }
}

fn check_marker(document: &OpenDocument, name: &str) {
    if let OpenDocument::Pdf(opened) = document {
        assert!(
            opened.session.model().pages[0]
                .annotations
                .iter()
                .any(|a| a.contents == MARK)
        );
    } else {
        assert!(
            !ro_shell::find::find(document, MARK, RU).is_empty(),
            "{name}"
        );
    }
}

struct Sandbox(PathBuf);

impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn abrupt_exit_recovers_five_documents_as_independent_copies() {
    // Только потомок получает путь к пустой тестовой папке. Оставляем его
    // вкладки открытыми и ждём принудительной остановки без закрытия и Drop.
    const CHILD: &str = "RO_TEST_CRASH_PROFILE";
    if let Some(folder) = std::env::var_os(CHILD) {
        let root = PathBuf::from(folder);
        let window = prepare_profile(&root.join("profile"), &root.join("docs"));
        assert_eq!(window.tabs().len(), 5);
        fs::write(root.join("ready"), b"").unwrap();
        std::thread::sleep(Duration::from_secs(30));
        panic!("Родитель не остановил процесс");
    }

    let path = std::env::temp_dir().join(format!("ro-crash-{:016x}", getrandom::u64().unwrap()));
    fs::create_dir(&path).unwrap();
    let root = Sandbox(path.canonicalize().unwrap());
    let mut child = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "recovery::profile::abrupt_exit_recovers_five_documents_as_independent_copies",
        ])
        .env(CHILD, &root.0)
        .spawn()
        .unwrap();
    let start = Instant::now();
    while !root.0.join("ready").is_file() {
        assert!(
            child.try_wait().unwrap().is_none(),
            "Сбой до записи черновиков"
        );
        if start.elapsed() >= Duration::from_secs(60) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("Не дождались черновиков");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    child.kill().unwrap();
    let status = child.wait().unwrap();
    assert!(!status.success());
    #[cfg(unix)]
    {
        use std::os::unix::process::ExitStatusExt;
        assert_eq!(status.signal(), Some(9));
    }
    let profile = root.0.join("profile");
    let docs = root.0.join("docs");
    check_profile(&profile, &docs);

    let recovery = Recovery::open(&profile.join("drafts")).unwrap();
    let mut window = Window::new(RU);
    for draft in recovery.found() {
        let (name, doc) = recovery
            .restore(&draft, &OpenOptions::default(), RU)
            .unwrap();
        let copy = root.0.join(&name);
        let id = window.open(name, None, doc);
        let tab = window.tab_mut(id).unwrap();
        tab.attach_draft(&draft);
        assert!(ro_shell::SaveJob::in_place(tab).is_none());
        let job = ro_shell::SaveJob::new_copy(tab, copy.clone());
        let saved = ro_shell::save(&job, RU).unwrap();
        tab.saved(&saved);
        assert!(!tab.document.is_dirty());
        let loaded = load(&copy, &OpenOptions::default(), RU).unwrap();
        check_marker(&loaded.document, &loaded.name);
        recovery.forget(tab);
    }
    assert_eq!(window.tabs().len(), 5);
    assert!(recovery.found().is_empty());
    for (name, original) in ro_fixtures::report(RU) {
        assert_eq!(fs::read(docs.join(name)).unwrap(), original);
    }
}
