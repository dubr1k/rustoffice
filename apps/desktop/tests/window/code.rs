//! Настройки и сворачивание на уровне окна.
use crate::desk::{COMMAND, Desk, folder};
use egui::{Key, Modifiers};
use ro_stage::text;
use std::fs;

#[test]
fn settings_persist_and_only_typing_changes_the_file() {
    for mode in ["compact", "standard", "ribbon"] {
        let root = folder(&format!("code-controls-{mode}"));
        let state = root.join("state");
        fs::create_dir(&state).unwrap();
        let settings = state.join("settings.json");
        fs::write(&settings, format!(r#"{{"interface":"{mode}"}}"#)).unwrap();
        let file = root.join("test.py");
        fs::write(&file, "if ok:").unwrap();
        let mut d = Desk::new(&state, vec![file.clone()]);
        d.click_on("Пробелы и табуляция");
        d.click_on("Направляющие");
        d.click_on("4 пробела ▾");
        d.click_on("2 пробела");
        assert!(!d.document().is_dirty());
        d.wait("настройки кода", |_| {
            let Ok(saved) = fs::read_to_string(&settings) else {
                return false;
            };
            saved.contains("\"code_indent\": 2")
                && saved.contains("\"code_whitespace\": true")
                && saved.contains("\"code_guides\": false")
        });
        drop(d);
        let mut d = Desk::new(&state, vec![file.clone()]);
        assert!(d.sees("2 пробела ▾"));
        d.click_on("if ok:");
        d.press(Key::End, Modifiers::NONE);
        d.press(Key::Enter, Modifiers::NONE);
        d.send(text("pass"));
        d.press(Key::S, COMMAND);
        d.wait("сохранение кода", |d| {
            !d.document().is_dirty()
        });
        assert_eq!(
            fs::read_to_string(file).unwrap(),
            "if ok:\n  pass",
            "{mode}"
        );
    }
}

#[test]
fn folded_search_and_save_keep_hidden_text_and_original_bytes() {
    let root = folder("code-folded-search");
    let file = root.join("sample.py");
    let source = "\u{feff}def имя():\r\n\tif ready:\r\n\t\tprint('слово')\r\n\treturn 1\r\nend";
    fs::write(&file, source).unwrap();
    let mut d = Desk::new(&root.join("state"), vec![file.clone()]);
    d.choose("Свернуть блок в строке 1");
    assert!(!d.sees("print("));
    assert!(!d.document().is_dirty());
    d.choose("Найти в документе");
    d.send(text("слово"));
    d.wait("поиск внутри блока", |d| {
        d.sees("1 из 1") && d.sees("print(")
    });
    d.press(Key::Escape, Modifiers::NONE);
    d.send(text("привет"));
    d.choose("Свернуть блок в строке 1");
    assert!(!d.sees("print("));
    d.press(Key::S, COMMAND);
    d.wait(
        "сохранение со свёрнутым блоком",
        |d| !d.document().is_dirty(),
    );
    assert_eq!(
        fs::read_to_string(&file).unwrap(),
        source.replace("слово", "привет")
    );
    d.click_on("Развернуть всё");
    assert!(d.sees("print("));
    d.press(Key::Z, COMMAND);
    d.press(Key::S, COMMAND);
    d.wait("отмена", |d| !d.document().is_dirty());
    assert_eq!(fs::read_to_string(file).unwrap(), source);
}
