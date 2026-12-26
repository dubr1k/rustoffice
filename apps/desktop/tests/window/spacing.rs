//! Быстрый выбор интервалов Writer из верхней строки.
use egui::{Key, Modifiers};
use ro_documents::OpenDocument;
use ro_stage::text;
use ro_writer::{LineSpacing, WriterSession};

use crate::desk::{COMMAND, Desk, folder, options};

const BUTTON: &str = "Интервалы между строками и абзацами";
const MORE: &str = "Другие варианты междустрочных интервалов…";
const REMOVE: &str = "Удалить интервал после абзаца";

fn session(document: &OpenDocument) -> &WriterSession {
    let OpenDocument::Writer(doc) = document else {
        panic!("активен не Writer");
    };
    &doc.session
}

#[test]
fn spacing_presets_in_all_three_toolbars_apply_to_the_selection_and_undo_together() {
    let mut desk = Desk::new(&folder("spacing-presets"), Vec::new());
    desk.press(Key::N, COMMAND);
    desk.send(text("Один"));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(text("Два"));
    desk.press(Key::A, COMMAND);
    let selection = *session(desk.document()).selection();
    assert_ne!(selection.anchor.paragraph, selection.head.paragraph);
    let check = |desk: &Desk, line| {
        let session = session(desk.document());
        assert_eq!(*session.selection(), selection);
        for p in session.model().paragraphs() {
            assert_eq!(p.format.line, line);
        }
    };
    for (mode, name, presets) in [
        ("", "", [("1,0", 240), ("1,15", 276)]),
        (
            "Компактный ▾",
            "Стандартный интерфейс",
            [("1,5", 360), ("2,0", 480)],
        ),
        (
            "Стандартный ▾",
            "Вкладочный интерфейс",
            [("2,5", 600), ("3,0", 720)],
        ),
    ] {
        if !mode.is_empty() {
            desk.click_on(mode);
            desk.click_on(name);
        }
        for (label, n) in presets {
            desk.choose(BUTTON);
            assert!(desk.sees(MORE));
            desk.click_on(label);
            assert!(!desk.sees(MORE));
            check(&desk, Some(LineSpacing::Multiple(n)));
            // Повторный выбор уже установленного значения не занимает шаг отмены.
            desk.choose(BUTTON);
            desk.click_on(label);
            desk.press(Key::Z, COMMAND);
            check(&desk, None);
        }
    }
}

#[test]
fn spacing_menu_restores_style_and_round_trips_in_docx() {
    let mut desk = Desk::new(&folder("spacing-docx"), Vec::new());
    desk.press(Key::N, COMMAND);
    desk.choose(BUTTON);
    assert!(desk.sees(REMOVE));
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(!desk.document().is_dirty());
    assert!(!desk.sees(MORE));
    for label in ["1,15", "Добавить интервал перед абзацем", REMOVE] {
        desk.choose(BUTTON);
        desk.click_on(label);
    }
    let bytes = desk.document().write().unwrap();
    let reopened = OpenDocument::open(bytes, &options()).unwrap();
    let p = &session(&reopened).model().paragraphs()[0].format;
    assert_eq!(p.line, Some(LineSpacing::Multiple(276)));
    assert_eq!((p.space_before, p.space_after), (Some(240), Some(0)));
    desk.choose(BUTTON);
    assert!(desk.sees("Удалить интервал перед абзацем"));
    desk.click_on("Добавить интервал после абзаца");
    let doc = session(desk.document()).model();
    let p = &doc.paragraphs()[0];
    assert_eq!(p.format.space_after, None);
    assert_eq!(doc.paragraph_format(p).space_after, Some(160));
    assert_eq!(p.format.space_before, Some(240));
    assert_eq!(p.format.line, Some(LineSpacing::Multiple(276)));
}

#[test]
fn spacing_popup_in_english_uses_a_decimal_point() {
    let state = folder("spacing-english");
    std::fs::write(
        state.join("settings.json"),
        r#"{"language":"en","inspector":false}"#,
    )
    .unwrap();
    let mut desk = Desk::new(&state, Vec::new());
    desk.press(Key::N, COMMAND);
    desk.choose("Line and Paragraph Spacing");
    for name in [
        "1.0",
        "1.15",
        "1.5",
        "2.0",
        "2.5",
        "3.0",
        "Line Spacing Options…",
        "Add Space Before Paragraph",
        "Remove Space After Paragraph",
    ] {
        assert!(desk.stage.find(name).is_some(), "{name}");
    }
    desk.click_on("Line Spacing Options…");
    assert!(desk.sees("Indents and spacing"));
    assert!(desk.sees("Line spacing"));
    assert!(!desk.document().is_dirty());
}
