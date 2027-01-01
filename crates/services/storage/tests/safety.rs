//! R01: сбой записи не портит ни оригинал, ни последний черновик.

use std::fs;
use std::path::PathBuf;

use ro_i18n::{Language, Localize};
use ro_storage::{Draft, Drafts, Fingerprint, StorageError, read, replace, write_new};

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("ro-storage-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn names(&self) -> Vec<String> {
        let files = fs::read_dir(&self.0).unwrap().flatten();
        let mut names: Vec<_> = files
            .map(|file| file.file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn new_copy_never_replaces_a_file() {
    let folder = Folder::new("new");
    let target = folder.0.join("Отчёт.docx");
    let stored = write_new(&target, b"first").unwrap();
    assert_eq!(stored.revision, Fingerprint::of(b"first"));
    assert_eq!(stored.size, 5);
    let again = write_new(&target, b"second");
    assert!(matches!(again, Err(StorageError::Exists(_))));
    assert_eq!(fs::read(&target).unwrap(), b"first");
    let missing = write_new(&folder.0.join("нет/файл"), b"x").unwrap_err();
    assert!(matches!(missing, StorageError::NotFound(_)));
    assert_ne!(
        missing.localize(Language::Russian),
        missing.localize(Language::English)
    );
    assert_eq!(folder.names(), ["Отчёт.docx"]);
}

#[cfg(unix)]
#[test]
fn dangling_link_is_not_followed() {
    let folder = Folder::new("link");
    let outside = folder.0.join("outside");
    std::os::unix::fs::symlink(&outside, folder.0.join("link")).unwrap();
    let written = write_new(&folder.0.join("link"), b"x");
    assert!(matches!(written, Err(StorageError::Exists(_))));
    assert!(!outside.exists());
}

#[test]
fn concurrent_copies_leave_one_complete_file() {
    use std::sync::Barrier;
    use std::thread;

    let folder = Folder::new("race");
    let target = folder.0.join("копия🙂.xlsx");
    let start = Barrier::new(8);
    let results = thread::scope(|scope| {
        let writers: Vec<_> = (0..8)
            .map(|index| {
                let (start, path) = (&start, &target);
                scope.spawn(move || {
                    let bytes = vec![index; 128 * 1024];
                    start.wait();
                    let result = write_new(path, &bytes);
                    (bytes, result)
                })
            })
            .collect();
        writers
            .into_iter()
            .map(|writer| writer.join().unwrap())
            .collect::<Vec<_>>()
    });
    let mut successes = 0;
    for (bytes, result) in results {
        match result {
            Ok(stored) => {
                successes += 1;
                assert_eq!(stored.revision, Fingerprint::of(&bytes));
                assert_eq!(fs::read(&target).unwrap(), bytes);
            }
            Err(error) => {
                assert!(matches!(error, StorageError::Exists(ref path) if path == &target));
            }
        }
    }
    assert_eq!(successes, 1);
    assert_eq!(folder.names(), ["копия🙂.xlsx"]);
}

#[test]
fn replacement_checks_the_original() {
    let folder = Folder::new("replace");
    let target = folder.0.join("book.xlsx");
    fs::write(&target, b"old").unwrap();
    let opened = Fingerprint::of(b"old");
    let stored = replace(&target, b"new", &opened).unwrap();
    assert_eq!(fs::read(&target).unwrap(), b"new");
    // Другая программа записала свой вариант.
    fs::write(&target, b"foreign").unwrap();
    let conflict = replace(&target, b"mine", &stored.revision);
    assert!(matches!(conflict, Err(StorageError::ChangedOutside(_))));
    assert_eq!(fs::read(&target).unwrap(), b"foreign");
    assert_eq!(folder.names(), ["book.xlsx"]);
}

#[cfg(unix)]
#[test]
fn replacement_keeps_link_and_permissions() {
    use std::os::unix::fs::{PermissionsExt, symlink};
    let folder = Folder::new("rights");
    let (real, link) = (folder.0.join("real"), folder.0.join("link"));
    fs::write(&real, b"old").unwrap();
    fs::set_permissions(&real, fs::Permissions::from_mode(0o640)).unwrap();
    symlink(&real, &link).unwrap();
    replace(&link, b"new", &Fingerprint::of(b"old")).unwrap();
    assert!(fs::symlink_metadata(&link).unwrap().is_symlink());
    assert_eq!(fs::read(&real).unwrap(), b"new");
    let mode = fs::metadata(&real).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o640);
}

#[test]
fn reading_has_limits() {
    let folder = Folder::new("read");
    let target = folder.0.join("file");
    fs::write(&target, b"12345").unwrap();
    assert_eq!(read(&target, 5).unwrap(), b"12345");
    assert_eq!(read(&target, u64::MAX).unwrap(), b"12345");
    let large = read(&target, 4);
    assert!(matches!(large, Err(StorageError::TooLarge { .. })));
    let folder = read(&folder.0, 4);
    assert!(matches!(folder, Err(StorageError::NotAFile(_))));
}

#[test]
fn drafts_survive_a_broken_write() {
    let folder = Folder::new("drafts");
    let drafts = Drafts::open(&folder.0.join("d")).unwrap();
    let draft = Draft {
        id: "tab-1".into(),
        source: None,
        source_revision: None,
        title: "Без имени".into(),
        extension: "md".into(),
        revision: String::new(),
        saved_at: 1,
    };
    drafts.save(draft.clone(), b"one").unwrap();
    let second = drafts.save(draft.clone(), b"two").unwrap();
    assert_eq!(drafts.list(), std::slice::from_ref(&second));
    assert_eq!(drafts.load(&second).unwrap(), b"two");
    // Обрыв: содержимое записано, карточка осталась прежней.
    fs::write(folder.0.join("d/tab-1.0123456789abcdef.draft"), b"thr").unwrap();
    assert_eq!(drafts.load(&drafts.list()[0]).unwrap(), b"two");
    // Повреждённый черновик не предлагается.
    let name = format!("d/tab-1.{}.draft", &second.revision[..16]);
    fs::write(folder.0.join(name), b"broken").unwrap();
    assert_eq!(drafts.list(), []);
    drafts.remove("tab-1").unwrap();
    assert_eq!(fs::read_dir(folder.0.join("d")).unwrap().count(), 0);
    let outside = Draft {
        id: "../evil".into(),
        ..draft
    };
    assert!(drafts.save(outside, b"x").is_err());
}

#[test]
fn fingerprints_are_readable() {
    let hash = Fingerprint::of(b"abc");
    let text = hash.to_string();
    assert!(text.starts_with("ba7816bf8f01cfea"));
    assert_eq!(Fingerprint::parse(&text), Some(hash));
    assert_eq!(Fingerprint::parse("ba78"), None);
    assert_eq!(Fingerprint::parse(&"я".repeat(32)), None);
    let (a, b) = (
        Fingerprint::of_parts(&[b"ab", b"c"]),
        Fingerprint::of_parts(&[b"a", b"bc"]),
    );
    assert_ne!(a, b);
}

/// Запускается вручную: `RO_SMALL_DISK` указывает на папку диска, где свободно
/// меньше 256 КиБ. Порядок подготовки записан в `docs/compatibility-results`.
#[test]
#[ignore = "нужен небольшой отдельный диск"]
fn full_disk_leaves_no_traces() {
    let disk = PathBuf::from(std::env::var_os("RO_SMALL_DISK").expect("RO_SMALL_DISK"));
    let folder = Folder(disk.join("ro-storage"));
    fs::create_dir_all(&folder.0).unwrap();
    let target = folder.0.join("book.xlsx");
    write_new(&target, b"old").unwrap();
    let drafts = Drafts::open(&folder.0.join("d")).unwrap();
    let draft = Draft {
        id: "tab".into(),
        source: None,
        source_revision: None,
        title: "book".into(),
        extension: "xlsx".into(),
        revision: String::new(),
        saved_at: 1,
    };
    let saved = drafts.save(draft.clone(), b"draft").unwrap();
    let large = vec![7; 1 << 20];
    let opened = Fingerprint::of(b"old");
    for error in [
        write_new(&folder.0.join("copy.xlsx"), &large).unwrap_err(),
        replace(&target, &large, &opened).unwrap_err(),
        drafts.save(draft, &large).unwrap_err(),
    ] {
        let text = error.localize(Language::English);
        assert!(text.starts_with("the disk is full"), "{text}");
    }
    assert_eq!(fs::read(&target).unwrap(), b"old");
    assert_eq!(drafts.load(&drafts.list()[0]).unwrap(), b"draft");
    assert_eq!(drafts.list(), [saved]);
    assert_eq!(folder.names(), ["book.xlsx", "d"]);
}

fn card(id: &str) -> Draft {
    Draft {
        id: id.into(),
        source: None,
        source_revision: None,
        title: "Тест".into(),
        extension: "md".into(),
        revision: String::new(),
        saved_at: 1,
    }
}

#[test]
fn retry_after_interrupted_snapshot_does_not_publish_incomplete_contents() {
    let folder = Folder::new("retry-draft");
    let drafts = Drafts::open(&folder.0).unwrap();
    let first = drafts.save(card("editor"), b"first").unwrap();
    let next = b"second revision";
    let intended = Fingerprint::of(next).to_string();
    let pending = folder.0.join(format!("editor.{}.draft", &intended[..16]));
    fs::write(&pending, b"sec").unwrap();
    assert_eq!(drafts.list(), [first]);
    let second = drafts.save(card("editor"), next).unwrap();
    assert_eq!(drafts.list(), std::slice::from_ref(&second));
    assert_eq!(drafts.load(&second).unwrap(), next);
}

#[cfg(unix)]
#[test]
fn unencodable_source_keeps_the_last_confirmed_draft() {
    use std::os::unix::ffi::OsStringExt;
    let folder = Folder::new("draft-encoding");
    let drafts = Drafts::open(&folder.0).unwrap();
    let saved = drafts.save(card("editor"), b"first").unwrap();
    let invalid = Draft {
        source: Some(std::ffi::OsString::from_vec(vec![0xff]).into()),
        ..card("editor")
    };
    assert!(drafts.save(invalid, b"second").is_err());
    assert_eq!(drafts.list(), std::slice::from_ref(&saved));
    assert_eq!(drafts.load(&saved).unwrap(), b"first");
}

#[test]
fn unrelated_or_invalid_cards_are_not_shown_twice_or_used_as_paths() {
    let folder = Folder::new("draft-names");
    let drafts = Drafts::open(&folder.0).unwrap();
    let mut saved = drafts.save(card("editor"), b"first").unwrap();
    fs::copy(folder.0.join("editor.json"), folder.0.join("leftover.json")).unwrap();
    assert_eq!(drafts.list(), std::slice::from_ref(&saved));
    saved.revision = "../old/../folder/".into();
    assert!(matches!(
        drafts.load(&saved),
        Err(StorageError::Verification(_))
    ));
}

#[test]
fn unreadable_history_index_never_authorizes_purging_previous_versions() {
    let folder = Folder::new("history-guard");
    let versions = ro_storage::Versions::open(&folder.0).unwrap();
    let doc = folder.0.join("report.md");
    versions.add(&doc, b"original", Some("До сбоя")).unwrap();
    let first = versions.list(&doc).pop().unwrap();
    let history = fs::read_dir(&folder.0)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let index = history.join("index.json");
    let backup = fs::read(&index).unwrap();
    for invalid in [
        b"[{".as_slice(),
        b"{\"schema\":2,\"list\":[]}",
        b"[{\"revision\":\"oops\",\"size\":1,\"saved_at\":2}]",
    ] {
        fs::write(&index, invalid).unwrap();
        assert!(versions.add(&doc, b"updated", None).is_err());
        assert!(versions.remove(&doc, &first).is_err());
        assert_eq!(fs::read(&index).unwrap(), invalid);
        assert_eq!(versions.load(&doc, &first).unwrap(), b"original");
    }
    fs::write(index, backup).unwrap();
    assert_eq!(versions.list(&doc), [first]);
}

#[test]
fn repeating_a_version_repairs_damaged_snapshot_data() {
    let folder = Folder::new("history-repair");
    let versions = ro_storage::Versions::open(&folder.0).unwrap();
    let doc = folder.0.join("report.md");
    versions.add(&doc, b"original", Some("До сбоя")).unwrap();
    let first = versions.list(&doc).pop().unwrap();
    let history = fs::read_dir(&folder.0)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    fs::write(
        history.join(format!("{}.version", first.revision)),
        b"broken",
    )
    .unwrap();
    assert!(versions.load(&doc, &first).is_err());
    versions.add(&doc, b"original", None).unwrap();
    assert_eq!(versions.load(&doc, &first).unwrap(), b"original");
    assert_eq!(versions.list(&doc), [first]);
}

#[test]
fn incompatible_history_and_unindexed_snapshots_survive_another_save() {
    let folder = Folder::new("history-rollback");
    let versions = ro_storage::Versions::open(&folder.0).unwrap();
    let doc = folder.0.join("report.md");
    versions.add(&doc, b"first", None).unwrap();
    let first = versions.list(&doc).pop().unwrap();
    let history = fs::read_dir(&folder.0)
        .unwrap()
        .next()
        .unwrap()
        .unwrap()
        .path();
    let index = history.join("index.json");
    let mut list = serde_json::to_value([&first]).unwrap();
    list[0]["future"] = true.into();
    let future = serde_json::to_vec(&list).unwrap();
    fs::write(&index, &future).unwrap();
    assert!(versions.add(&doc, b"second", None).is_err());
    assert_eq!(fs::read(&index).unwrap(), future);
    fs::remove_file(index).unwrap();
    versions.add(&doc, b"second", None).unwrap();
    assert_eq!(versions.load(&doc, &first).unwrap(), b"first");
}

#[cfg(unix)]
#[test]
fn a_link_cannot_become_a_draft_body() {
    let folder = Folder::new("draft-link");
    let drafts = Drafts::open(&folder.0).unwrap();
    let saved = drafts.save(card("editor"), b"first").unwrap();
    let next = b"second";
    let next_hash = Fingerprint::of(next).to_string();
    let target = folder.0.join("source");
    fs::write(&target, next).unwrap();
    let pending = folder.0.join(format!("editor.{}.draft", &next_hash[..16]));
    std::os::unix::fs::symlink(&target, &pending).unwrap();
    assert!(drafts.save(card("editor"), next).is_err());
    assert_eq!(drafts.list(), [saved]);
    assert!(pending.is_symlink());
    assert_eq!(fs::read(target).unwrap(), next);
}
