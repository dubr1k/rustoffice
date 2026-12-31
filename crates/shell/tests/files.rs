//! Сохранение, повторное открытие и черновики.

use std::fs;
use std::path::PathBuf;

use ro_documents::{DocumentKind, OpenOptions};
use ro_i18n::Language;
use ro_shell::{Action, Recovery, SaveJob, TabId, Window, actions, blank, load, save};

const RU: Language = Language::Russian;

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ro-shell-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(fs::canonicalize(path).unwrap())
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn options() -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = RU;
    options
}

fn open(window: &mut Window, kind: DocumentKind) -> TabId {
    let (name, document) = blank(kind, &options()).unwrap();
    window.open(name, None, document)
}

fn type_text(window: &mut Window, id: TabId, text: &str) {
    let document = &mut window.tab_mut(id).unwrap().document;
    actions::paste(document, text, RU).unwrap();
}

#[test]
fn saving_tracks_the_written_revision() {
    let folder = Folder::new("save");
    let path = folder.0.join("Отчёт.docx");
    let mut window = Window::new(RU);
    let id = open(&mut window, DocumentKind::Writer);
    type_text(&mut window, id, "Первый");
    let job = SaveJob::copy_to(window.tab(id).unwrap(), path.clone());
    // Пока файл записывался, пользователь продолжил печатать.
    type_text(&mut window, id, " второй");
    let saved = save(&job, RU).unwrap();
    let tab = window.tab_mut(saved.target.tab).unwrap();
    tab.saved(&saved);
    assert!(tab.document.is_dirty());
    assert_eq!(tab.name, "Отчёт.docx");
    let saved = save(&SaveJob::in_place(tab).unwrap(), RU).unwrap();
    tab.saved(&saved);
    assert!(!tab.document.is_dirty());

    let loaded = load(&path, &options(), RU).unwrap();
    let again = window.open(loaded.name, Some(loaded.source), loaded.document);
    let tab = window.tab_mut(again).unwrap();
    actions::run(&mut tab.document, &Action::SelectAll, RU).unwrap();
    assert_eq!(
        actions::copy(&tab.document, RU).as_deref(),
        Some("Первый второй")
    );
}

#[test]
fn export_can_replace_only_the_exact_dialog_path() {
    use ro_shell::store_export;

    let folder = Folder::new("export-extension");
    let picked = folder.0.join("План.v2");
    let target = folder.0.join("План.v2.pdf");
    fs::write(&picked, b"selected").unwrap();
    // Пока готовился экспорт, итоговое имя занял другой файл.
    fs::write(&target, b"existing").unwrap();
    let error = store_export(&picked, &target, b"export", None, RU).unwrap_err();
    assert!(error.contains("План.v2.pdf"));
    assert_eq!(fs::read(&target).unwrap(), b"existing");
    assert_eq!(fs::read(&picked).unwrap(), b"selected");

    fs::remove_file(&target).unwrap();
    store_export(&picked, &target, b"new", Some(&picked), RU).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"new");
    store_export(&target, &target, b"confirmed", Some(&picked), RU).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"confirmed");
    assert!(store_export(&picked, &picked, b"blocked", Some(&picked), RU).is_err());
    assert_eq!(fs::read(&picked).unwrap(), b"selected");
}

#[test]
fn automatic_extension_never_confirms_replacement() {
    let folder = Folder::new("implicit-extension");
    let samples = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic");
    for name in ["W01.docx", "X01.xlsx", "P01.pptx", "M01.md", "F01.pdf"] {
        let mut window = Window::new(RU);
        let opened = load(&samples.join(name), &options(), RU).unwrap();
        let id = window.open(opened.name, Some(opened.source), opened.document);
        let tab = window.tab(id).unwrap();
        let path = folder
            .0
            .join(format!("План.v2.{}", tab.document.plain_extension()));
        let picked = folder.0.join("План.v2");
        let job = SaveJob::from_dialog(tab, picked);
        // Файл появился уже после закрытия диалога.
        fs::write(&path, "чужие данные").unwrap();
        assert!(save(&job, RU).is_err(), "{name}");
        assert_eq!(fs::read_to_string(&path).unwrap(), "чужие данные");
        fs::remove_file(&path).unwrap();
        assert_eq!(save(&job, RU).unwrap().stored.path, path);
        assert!(save(&job, RU).is_err());
    }
}

#[test]
fn copy_replaces_the_file_chosen_by_the_user() {
    let folder = Folder::new("copy");
    let path = folder.0.join("Заметка.MD");
    fs::write(&path, "прежнее содержимое").unwrap();
    let mut window = Window::new(RU);
    let id = open(&mut window, DocumentKind::Markdown);
    type_text(&mut window, id, "новое");
    let job = SaveJob::from_dialog(window.tab(id).unwrap(), path.clone());
    save(&job, RU).unwrap();
    assert_eq!(fs::read_to_string(&path).unwrap(), "новое");
}

#[test]
#[cfg(unix)]
fn copy_through_symlink_cannot_replace_the_open_document() {
    let folder = Folder::new("linked-copy");
    let path = folder.0.join("original.md");
    let link = folder.0.join("alias.md");
    fs::write(&path, "раз").unwrap();
    std::os::unix::fs::symlink(&path, &link).unwrap();
    let mut window = Window::new(RU);
    let id = open(&mut window, DocumentKind::Markdown);
    type_text(&mut window, id, "два");
    let tab = window.tab_mut(id).unwrap();
    tab.saved(&save(&SaveJob::from_dialog(tab, link.clone()), RU).unwrap());
    assert_eq!(fs::read_to_string(&path).unwrap(), "два");
    fs::write(&path, "чужие изменения").unwrap();
    for target in [&link, &path] {
        assert!(save(&SaveJob::from_dialog(tab, target.clone()), RU).is_err());
        assert_eq!(fs::read_to_string(&path).unwrap(), "чужие изменения");
    }
}

#[test]
fn file_changed_by_another_program_is_not_overwritten() {
    let folder = Folder::new("conflict");
    let path = folder.0.join("a.md");
    fs::write(&path, "раз").unwrap();
    let loaded = load(&path, &options(), RU).unwrap();
    let mut window = Window::new(RU);
    let id = window.open(loaded.name, Some(loaded.source), loaded.document);
    assert_eq!(window.find(&path), Some(id));
    type_text(&mut window, id, "мой ");
    fs::write(&path, "чужой").unwrap();
    let job = SaveJob::in_place(window.tab(id).unwrap()).unwrap();
    assert!(save(&job, RU).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "чужой");
    assert!(window.tab(id).unwrap().document.is_dirty());
    let same = SaveJob::copy_to(window.tab(id).unwrap(), path.clone());
    assert!(save(&same, RU).is_err());
    assert_eq!(fs::read_to_string(&path).unwrap(), "чужой");
    // Копия в другое место остаётся доступной.
    let copy = folder.0.join("b.md");
    save(&SaveJob::copy_to(window.tab(id).unwrap(), copy.clone()), RU).unwrap();
    assert_eq!(fs::read_to_string(copy).unwrap(), "мой раз");
}

#[test]
fn unsaved_work_survives_a_crash() {
    let folder = Folder::new("drafts");
    let mut window = Window::new(RU);
    let id = open(&mut window, DocumentKind::Markdown);
    let recovery = Recovery::open(&folder.0).unwrap();
    assert!(recovery.plan(window.tab_mut(id).unwrap()).is_none());
    type_text(&mut window, id, "важное");
    let job = recovery.plan(window.tab_mut(id).unwrap()).unwrap();
    let (tab, revision) = recovery.write(job, RU).unwrap();
    window.tab_mut(tab).unwrap().drafted(revision);
    // Без новых правок черновик не переписывается.
    assert!(recovery.plan(window.tab_mut(id).unwrap()).is_none());
    assert!(recovery.found().is_empty());

    // Следующий запуск находит черновик прежнего.
    std::thread::sleep(std::time::Duration::from_millis(5));
    let next = Recovery::open(&folder.0).unwrap();
    let found = next.found();
    assert_eq!(found.len(), 1);
    let (name, document) = next.restore(&found[0], &options(), RU).unwrap();
    assert_eq!(name, "Без названия (восстановлено).md");
    assert!(
        matches!(&document, ro_documents::OpenDocument::Markdown(opened)
        if opened.session.model().text() == "важное")
    );
    assert!(document.is_dirty());
    let restored = window.open(name, None, document);
    let tab = window.tab_mut(restored).unwrap();
    tab.attach_draft(&found[0]);
    assert!(next.plan(tab).is_none());
    type_text(&mut window, restored, "!");
    let tab = window.tab_mut(restored).unwrap();
    next.write(next.plan(tab).unwrap(), RU).unwrap();
    let again = next.found();
    assert_eq!(again.len(), 1);
    let (name, _) = next.restore(&again[0], &options(), RU).unwrap();
    assert_eq!(name, tab.name);
    let late = next.plan(tab).unwrap();
    assert!(next.plan(tab).is_none());
    next.forget(tab);
    next.write(late, RU).unwrap();
    assert!(next.found().is_empty());
}

#[test]
fn monthly_report_recovers_all_five_copies_without_changing_originals() {
    use ro_documents::OpenDocument;
    use ro_pdf::{AnnotationKind, Rect};

    let root = Folder::new("five-drafts");
    let samples = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/monthly-report/ru");
    let names = [
        "report.docx",
        "book.xlsx",
        "deck.pptx",
        "plan.md",
        "invoice.pdf",
    ];
    let folder = root.0.join("drafts");
    let recovery = Recovery::open(&folder).unwrap();
    let mut window = Window::new(RU);
    for name in names {
        let path = root.0.join(name);
        fs::copy(samples.join(name), &path).unwrap();
        let file = load(&path, &options(), RU).unwrap();
        let id = window.open(file.name, Some(file.source), file.document);
        let tab = window.tab_mut(id).unwrap();
        if let OpenDocument::Pdf(opened) = &mut tab.document {
            let note = opened
                .session
                .model()
                .annotate(
                    0,
                    AnnotationKind::Note,
                    Rect::new(10.0, 10.0, 20.0, 20.0),
                    "Ink23",
                    "Test",
                )
                .unwrap();
            opened.session.commit(note).unwrap();
        } else {
            actions::paste(&mut tab.document, "Ink23", RU).unwrap();
        }
        recovery.write(recovery.plan(tab).unwrap(), RU).unwrap();
    }
    drop(window);
    std::thread::sleep(std::time::Duration::from_millis(5));
    let next = Recovery::open(&folder).unwrap();
    let mut window = Window::new(RU);
    let drafts = next.found();
    assert_eq!(drafts.len(), names.len());
    for draft in drafts {
        let (name, document) = next.restore(&draft, &options(), RU).unwrap();
        assert!(document.is_dirty());
        if let OpenDocument::Pdf(opened) = &document {
            assert!(
                opened.session.model().pages[0]
                    .annotations
                    .iter()
                    .any(|a| a.contents == "Ink23")
            );
        } else {
            assert!(
                !ro_shell::find::find(&document, "Ink23", RU).is_empty(),
                "{name}"
            );
        }
        let id = window.open(name, None, document);
        let tab = window.tab_mut(id).unwrap();
        tab.attach_draft(&draft);
        assert!(SaveJob::in_place(tab).is_none());
        assert!(next.plan(tab).is_none());
        next.forget(tab);
    }
    assert!(next.found().is_empty());
    for name in names {
        assert_eq!(
            fs::read(root.0.join(name)).unwrap(),
            fs::read(samples.join(name)).unwrap()
        );
    }
}
