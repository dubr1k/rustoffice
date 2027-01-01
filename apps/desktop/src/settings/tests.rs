use std::fs;
use std::path::PathBuf;

use ro_i18n::Language;
use serde_json::{Value, json};

use super::{MAX_BYTES, Settings};

struct Profile(PathBuf);
impl Profile {
    fn new() -> Self {
        let path =
            std::env::temp_dir().join(format!("ro-settings-{:x}", getrandom::u64().unwrap()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Profile {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn legacy_profile_uses_manual_updates_and_retains_newer_fields_after_rollback() {
    let dir = Profile::new();
    let file = dir.0.join("settings.json");
    // У 0.1.0 ещё не было поля updates. Соседние поля могут добавить версии новее этой.
    let old = json!({"language":"en","theme":"dark","keeps_versions":false,
        "writer_counts":{"words":false,"future_counter":true},
        "future_layout":{"side":"left"}});
    fs::write(&file, old.to_string()).unwrap();
    let mut loaded = Settings::load(&dir.0);
    assert_eq!(loaded.language(), Some(Language::English));
    assert_eq!(loaded.updates, crate::updates::Mode::Manual);
    assert!(!loaded.keeps_versions);
    loaded.theme = "light".into();
    loaded.save(&dir.0, Language::English).unwrap();
    let json: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(json["future_layout"], old["future_layout"]);
    assert_eq!(json["writer_counts"], old["writer_counts"]);
    assert_eq!(json["theme"], "light");
    assert_eq!(Settings::load(&dir.0), loaded);
}

#[test]
fn one_incompatible_setting_does_not_reset_the_language_or_lose_the_old_value() {
    let dir = Profile::new();
    let file = dir.0.join("settings.json");
    let supplied = json!({"language":"ru","author":"Отчёт","theme":"dark",
      "updates":{"channel":"new"},"outline_width":{"points":280},
      "assistant":{"unknown":true}});
    fs::write(&file, supplied.to_string()).unwrap();
    let mut settings = Settings::load(&dir.0);
    assert_eq!(settings.author, "Отчёт");
    assert_eq!(settings.language(), Some(Language::Russian));
    assert_eq!(settings.theme, "dark");
    assert_eq!(settings.updates, crate::updates::Mode::Manual);
    assert!(settings.assistant.is_none());
    settings.code_indent = 4;
    settings.save(&dir.0, Language::Russian).unwrap();
    let result: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    for field in ["outline_width", "updates", "assistant"] {
        assert_eq!(result[field], supplied[field], "{field}");
    }
    settings.outline_width = 350;
    settings.save(&dir.0, Language::Russian).unwrap();
    assert_eq!(Settings::load(&dir.0), settings);
}

#[test]
fn an_unreadable_or_oversized_profile_is_not_replaced_by_defaults() {
    let dir = Profile::new();
    let file = dir.0.join("settings.json");
    for invalid in [
        b"[".to_vec(),
        b"[]".to_vec(),
        vec![b' '; MAX_BYTES as usize + 1],
    ] {
        fs::write(&file, &invalid).unwrap();
        let fallback = Settings::load(&dir.0);
        assert_eq!(fallback, Settings::default());
        for lang in Language::ALL {
            assert!(fallback.save(&dir.0, lang).is_err());
            assert_eq!(fs::read(&file).unwrap(), invalid);
        }
    }
    let too_large = Settings {
        author: "a".repeat(MAX_BYTES as usize),
        ..Settings::default()
    };
    fs::remove_file(&file).unwrap();
    assert!(too_large.save(&dir.0, Language::English).is_err());
    assert!(!file.exists());
}
