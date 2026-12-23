//! Замена файла, который в ту же секунду читает другая программа.
//!
//! В Windows антивирус, поиск и синхронизация открывают только что
//! записанные файлы. Замена открытого файла там может получить отказ в
//! доступе, хотя через мгновение пройдёт. Сохранение не должно из-за этого
//! срываться.

use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use ro_storage::{Fingerprint, read, replace};

struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn replacement_survives_a_reader() {
    let folder = std::env::temp_dir().join(format!("ro-busy-{}", std::process::id()));
    let _ = fs::remove_dir_all(&folder);
    fs::create_dir_all(&folder).unwrap();
    let folder = Folder(folder);
    let target = folder.0.join("settings.json");
    fs::write(&target, b"0").unwrap();
    let stop = Arc::new(AtomicBool::new(false));
    let reader = {
        let (stop, target) = (Arc::clone(&stop), target.clone());
        thread::spawn(move || {
            // Читатель открывает файл снова и снова с паузой в миллисекунду,
            // как сканер или окно ожидания в тестах. Файл, который держат
            // открытым без перерыва, Windows не даст заменить никому.
            while !stop.load(Ordering::Relaxed) {
                let _ = read(&target, 1 << 20);
                thread::sleep(Duration::from_millis(1));
            }
        })
    };
    let mut current = b"0".to_vec();
    for round in 1..=200 {
        let next = round.to_string().into_bytes();
        let done = replace(&target, &next, &Fingerprint::of(&current));
        assert!(done.is_ok(), "замена {round}: {done:?}");
        current = next;
    }
    stop.store(true, Ordering::Relaxed);
    reader.join().unwrap();
    assert_eq!(fs::read(&target).unwrap(), current);
    let names: Vec<_> = fs::read_dir(&folder.0).unwrap().flatten().collect();
    assert_eq!(names.len(), 1, "остались временные файлы");
}
