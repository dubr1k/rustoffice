//! Панель рецензирования не требует открытого инспектора.
use super::desk::{COMMAND, Desk, file, folder};
use super::fields::{copy, saved};
use egui::{Event, Key, Modifiers};
use ro_documents::{DocumentKind, OpenDocument};
use std::fs;

fn writer(desk: &Desk) -> &ro_writer::Document {
    let OpenDocument::Writer(doc) = desk.document() else {
        panic!("Writer")
    };
    doc.session.model()
}

#[test]
fn reviewer_survives_restart_and_a_decision_is_undoable() {
    let root = folder("review-preferences");
    let path = file(&root, DocumentKind::Writer, "author.docx");
    fs::write(root.join("settings.json"), r#"{"inspector":false}"#).unwrap();
    let mut desk = Desk::new(&root, vec![path.clone()]);
    desk.choose("Рецензирование");
    desk.choose("Настройки рецензирования");
    desk.send(vec![Event::Text("Анна".into())]);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.wait("автор записан", |_| {
        fs::read_to_string(root.join("settings.json")).is_ok_and(|s| s.contains("Анна"))
    });
    assert!(!desk.document().is_dirty());
    drop(desk);
    let before = fs::read(&path).unwrap();
    let mut desk = Desk::new(&root, vec![path.clone()]);
    desk.choose("Рецензирование");
    assert!(!desk.sees("Ваше имя"));
    desk.click_on("Записывать исправления");
    assert!(writer(&desk).tracks_changes);
    desk.send(vec![Event::Text("Решение".into())]);
    assert_eq!(writer(&desk).count_revisions(), (1, 0));
    assert_eq!(writer(&desk).revisions()[0].mark.author, "Анна");
    desk.press(Key::S, COMMAND);
    saved(&mut desk, &path, &before);
    drop(desk);
    let mut desk = Desk::new(&root, vec![path]);
    assert!(writer(&desk).tracks_changes);
    assert_eq!(writer(&desk).revisions()[0].mark.author, "Анна");
    desk.choose("Рецензирование");
    desk.click_on("Следующее");
    desk.click_on("Отклонить");
    assert_eq!(desk.writer_text(), "");
    desk.press(Key::Z, COMMAND);
    assert_eq!(writer(&desk).count_revisions(), (1, 0));
    desk.click_on("Принять");
    assert_eq!(writer(&desk).count_revisions(), (0, 0));
    assert_eq!(desk.writer_text(), "Решение");
}

#[test]
fn review_tools_follow_the_editor_in_all_interfaces() {
    for mode in ["compact", "standard", "ribbon"] {
        let panel = if mode == "ribbon" {
            "Панель рецензирования"
        } else {
            "Рецензирование"
        };
        let root = folder(&format!("review-tools-{mode}"));
        let settings = format!(r#"{{"author":"Мария","interface":"{mode}","inspector":false}}"#);
        fs::write(root.join("settings.json"), settings).unwrap();
        let reader = root.join("reopened");
        fs::create_dir(&reader).unwrap();
        fs::write(
            reader.join("settings.json"),
            format!(r#"{{"interface":"{mode}","inspector":false}}"#),
        )
        .unwrap();
        let docs = [
            (DocumentKind::Writer, "W.docx"),
            (DocumentKind::Sheets, "X.xlsx"),
            (DocumentKind::Slides, "P.pptx"),
            (DocumentKind::Markdown, "M.md"),
        ];
        let files = docs
            .into_iter()
            .map(|(kind, name)| file(&root, kind, name))
            .chain([copy(&root, "F.pdf")])
            .collect();
        let mut desk = Desk::new(&root, files);
        desk.choose(panel);
        for (kind, name) in docs {
            desk.click_on(name);
            assert_eq!(
                desk.sees("Записывать исправления"),
                kind == DocumentKind::Writer
            );
            if kind == DocumentKind::Markdown {
                assert!(desk.sees("История версий"));
                assert!(!desk.sees("Новое примечание"));
                desk.click_on("Правки с открытия");
                desk.wait("журнал Markdown", |d| {
                    d.sees("С открытия документа правок не было.")
                });
                desk.press(Key::Escape, Modifiers::NONE);
                assert!(!desk.document().is_dirty());
            } else {
                desk.click_on("Новое примечание");
                desk.send(vec![Event::Text("Проверить".into())]);
                desk.click_on("Добавить");
                assert!(desk.sees("Мария"), "{}", desk.stage.text());
                assert!(desk.sees("Проверить"), "{}", desk.stage.text());
                assert!(desk.document().is_dirty());
                assert!(!desk.sees("Ваше имя"));
                let path = root.join(name);
                let before = fs::read(&path).unwrap();
                desk.press(Key::S, COMMAND);
                saved(&mut desk, &path, &before);
                let mut reopened = Desk::new(&reader, vec![path]);
                reopened.choose(panel);
                reopened.click_on("Обсуждения");
                assert!(reopened.sees("Мария"), "{name} {}", reopened.stage.text());
                assert!(
                    reopened.sees("Проверить"),
                    "{name} {}",
                    reopened.stage.text()
                );
            }
        }
        desk.click_on("F.pdf");
        assert!(desk.sees("Заметка"));
        assert!(!desk.sees("Записывать исправления"));
        assert!(!desk.document().is_dirty());
    }
}

#[test]
fn writer_ribbon_has_its_own_tracking_switch_and_author() {
    let root = folder("review-ribbon");
    let path = file(&root, DocumentKind::Writer, "review.docx");
    fs::write(
        root.join("settings.json"),
        r#"{"interface":"ribbon","inspector":false}"#,
    )
    .unwrap();
    let mut desk = Desk::new(&root, vec![path]);
    desk.click_on("Рецензирование");
    desk.click_on("Запись исправлений");
    assert!(writer(&desk).tracks_changes);
    assert!(!desk.app.window().panels.shows(ro_shell::Panel::Inspector));
    desk.click_on("Автор");
    desk.send(vec![Event::Text("Иван".into())]);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(vec![Event::Text("Правка".into())]);
    assert_eq!(writer(&desk).revisions()[0].mark.author, "Иван");
    desk.click_on("Запись исправлений");
    assert!(!writer(&desk).tracks_changes);
}
