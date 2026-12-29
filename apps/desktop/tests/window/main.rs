//! Окно целиком: клавиши и щелчки проходят тот же путь, что у пользователя.

mod accessibility;
mod assistant;
mod code;
mod desk;
mod editing;
mod entry;
mod fields;
mod outline;
mod pdf_images;
mod pdf_navigation;
mod pdf_thumbnails;
mod recognition;
mod review;
mod slides;
mod sorting;
mod spacing;
#[cfg(target_os = "macos")]
mod trackpad;
mod versions;
mod word_count;

#[test]
fn updates_open_from_palette_without_a_document_in_both_languages() {
    use egui::{Key, Modifiers};
    for (lang, manual, check) in [
        ("ru", "Вручную", "Проверить обновления"),
        ("en", "Manual", "Check for updates"),
    ] {
        let folder = desk::folder(&format!("updates-dialog-{lang}"));
        std::fs::write(
            folder.join("settings.json"),
            format!(r#"{{"language":"{lang}","theme":"dark"}}"#),
        )
        .unwrap();
        let mut desk = desk::Desk::sized(560., 500., &folder, vec![]);
        desk.open_commands();
        desk.send(vec![egui::Event::Text("github".into())]);
        desk.press(Key::Enter, Modifiers::NONE);
        assert!(desk.sees(manual), "{}", desk.stage.text());
        assert!(desk.sees(check), "{}", desk.stage.text());
        desk.press(Key::Escape, Modifiers::NONE);
        assert!(!desk.sees(check));
    }
}

#[test]
fn updates_history_is_separate_and_reopens_on_latest() {
    use egui::{Key, Modifiers};
    for (lang, history, latest, summary) in [
        (
            "ru",
            "История выпусков",
            "Что нового",
            "Первый тестовый выпуск",
        ),
        ("en", "Release history", "What’s new", "First test release"),
    ] {
        let folder = desk::folder(&format!("updates-history-{lang}"));
        std::fs::write(
            folder.join("settings.json"),
            format!(r#"{{"language":"{lang}","theme":"light"}}"#),
        )
        .unwrap();
        let mut desk = desk::Desk::sized(540., 840., &folder, vec![]);
        for _ in 0..2 {
            desk.open_commands();
            desk.send(vec![egui::Event::Text("github".into())]);
            desk.press(Key::Enter, Modifiers::NONE);
            assert!(desk.sees(latest), "{}", desk.stage.text());
            assert!(!desk.sees("0.1.0"));
            desk.click_on(history);
            assert!(
                desk.sees("0.1.0") && desk.sees(summary),
                "{}",
                desk.stage.text()
            );
            desk.choose(latest);
            assert!(!desk.sees("0.1.0"));
            desk.click_on(history);
            assert!(desk.sees("0.1.0"));
            desk.press(Key::Escape, Modifiers::NONE);
        }
    }
}
