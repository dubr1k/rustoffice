//! Файлы в Git совпадают с тем, что создаёт генератор.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

const FOLDER: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../fixtures/synthetic");

fn files(folder: &Path, output: &mut BTreeSet<PathBuf>) {
    for entry in fs::read_dir(folder).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, output);
        } else {
            output.insert(path);
        }
    }
}

#[test]
fn committed_files_match_the_generator() {
    let folder = Path::new(FOLDER);
    let mut expected = BTreeSet::from([folder.join("README.md")]);
    for sample in ro_fixtures::samples() {
        let path = folder.join(&sample.path);
        let saved = fs::read(&path).unwrap_or_default();
        assert!(
            saved == sample.bytes,
            "{} отличается: cargo run -p ro-fixtures -- fixtures/synthetic",
            sample.path
        );
        expected.insert(path);
    }
    let mut actual = BTreeSet::new();
    files(folder, &mut actual);
    assert_eq!(actual, expected);
}

/// Журнал ключей у пользователя один: с общими ключами второй комплект
/// получил бы отказ.
#[test]
fn both_report_kits_can_run_one_after_another() {
    let mut keys = BTreeSet::new();
    for sample in ro_fixtures::samples() {
        if sample.path.ends_with("changes.json") {
            let request: Value = serde_json::from_slice(&sample.bytes).unwrap();
            for item in request["items"].as_array().unwrap() {
                let key = item["key"].as_str().unwrap().to_owned();
                assert!(keys.insert(key), "{}: {}", sample.path, item["key"]);
            }
        }
    }
    assert_eq!(keys.len(), 10);
}
