//! Левую панель проверяем по нарисованным строкам, отдельно от масштаба документа.

use super::desk::{Desk, folder};
use std::fs;

fn points(desk: &Desk, label: &str) -> f32 {
    let shape = desk.stage.text_shape(label).unwrap();
    shape.galley.job.sections[0].format.font_id.size
}

#[test]
fn nested_headings_are_as_readable_as_the_root() {
    let root = folder("outline-levels");
    let path = root.join("levels.md");
    fs::write(&path, "# Раздел 1\n## Раздел 2\n###### Раздел 3\n").unwrap();
    let desk = Desk::new(&root, vec![path]);
    let line = |text| desk.stage.find(text).unwrap();
    let title = line("Оглавление");
    let first = line("Раздел 1");
    let second = line("Раздел 2");
    let last = line("Раздел 3");
    assert!(first.left() < second.left() && second.left() < last.left());
    for label in ["Раздел 1", "Раздел 2", "Раздел 3"] {
        assert_eq!(points(&desk, label), 16.0);
    }
    for row in [first, second, last] {
        assert!(row.height() >= title.height(), "{row:?} < {title:?}");
    }
    assert!(first.bottom() < second.top() && second.bottom() < last.top());
}

#[test]
fn size_survives_relaunch_and_does_not_change_the_document() {
    let root = folder("outline-size");
    let path = root.join("plan.md");
    let source = "## Раздел 1\n\n## Раздел 2\n";
    fs::write(&path, source).unwrap();
    let mut desk = Desk::new(&root, vec![path.clone()]);
    let height = |desk: &Desk| desk.stage.find("Раздел 1").unwrap().height();
    let normal = height(&desk);
    let initial_zoom = desk.app.window().active().unwrap().zoom();
    desk.click_on("Aa");
    assert!(desk.sees("Размер текста левой панели"));
    desk.click_on("24 пт");
    let large = height(&desk);
    assert!(large > normal);
    assert_eq!(points(&desk, "Раздел 1"), 24.0);
    assert!(!desk.sees("Размер текста левой панели"));
    assert_eq!(desk.app.window().active().unwrap().zoom(), initial_zoom);
    assert!(!desk.document().is_dirty());
    let saved = |size| {
        let bytes = fs::read(root.join("settings.json")).unwrap_or_default();
        let data = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
        data["outline_size"] == size
    };
    desk.wait("сохранение кегля", |_| saved(24));
    drop(desk);

    let mut desk = Desk::new(&root, vec![path.clone()]);
    assert_eq!(points(&desk, "Раздел 1"), 24.0);
    desk.click_on("Раздел 2");
    let ro_documents::OpenDocument::Markdown(opened) = desk.document() else {
        panic!("не открыт Markdown");
    };
    assert_eq!(
        opened.session.selection().head,
        source.find("## Раздел 2").unwrap()
    );
    desk.click_on("Aa");
    desk.click_on("12 пт");
    assert!(height(&desk) < normal);
    assert_eq!(points(&desk, "Раздел 1"), 12.0);
    desk.click_on("Aa");
    desk.click_on("16 пт · по умолчанию");
    assert_eq!(points(&desk, "Раздел 1"), 16.0);
    desk.wait("возврат к обычному кеглю", |_| {
        saved(16)
    });
    assert!(!desk.document().is_dirty());
    assert_eq!(fs::read_to_string(path).unwrap(), source);
}

#[test]
fn old_or_invalid_sizes_do_not_reset_other_preferences() {
    let root = folder("outline-old-settings");
    let path = root.join("plan.md");
    fs::write(&path, "## A heading\n").unwrap();
    for field in [
        "",
        r#","outline_size":-1"#,
        r#","outline_size":"bad""#,
        r#","outline_size":999999"#,
    ] {
        let settings = format!(r#"{{"theme":"dark","language":"en"{field}}}"#);
        fs::write(root.join("settings.json"), settings).unwrap();
        let mut desk = Desk::new(&root, vec![path.clone()]);
        assert_eq!(desk.app.window().theme, ro_shell::Theme::Dark);
        assert!(desk.sees("Contents"));
        desk.stage.ctx.enable_accesskit();
        desk.send(Vec::new());
        let tree = desk.stage.accessibility().unwrap();
        assert!(
            tree.nodes
                .iter()
                .any(|(_, n)| n.label() == Some("Sidebar text size, 16 pt"))
        );
        desk.click_on("Aa");
        assert!(desk.sees("16 pt · default"));
        desk.press(egui::Key::Escape, egui::Modifiers::NONE);
        assert!(!desk.sees("Sidebar text size"));
        assert!(!desk.document().is_dirty());
    }
}

#[test]
fn changing_size_keeps_the_scrolled_list_and_its_jump_targets() {
    let root = folder("outline-scroll");
    let path = root.join("long.md");
    let source = (1..=240)
        .map(|i| format!("## Раздел {i}\n"))
        .collect::<String>();
    fs::write(&path, &source).unwrap();
    let mut desk = Desk::new(&root, vec![path]);
    let origin = desk.stage.find("Раздел 1").unwrap().center();
    desk.send(vec![
        egui::Event::PointerMoved(origin),
        egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: egui::vec2(0.0, -1800.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        },
    ]);
    for _ in 0..5 {
        desk.send(Vec::new());
    }
    let visible = |desk: &Desk| {
        (1usize..=240)
            .find(|n| {
                desk.stage
                    .find(&format!("Раздел {n}"))
                    .is_some_and(|rect| rect.left() < 220.0 && rect.center().y > origin.y)
            })
            .unwrap()
    };
    let first = visible(&desk);
    assert!(first > 30, "{first}");
    desk.click_on("Aa");
    desk.click_on("24 пт");
    assert!(first.abs_diff(visible(&desk)) <= 1);
    let next = format!("Раздел {}", first + 2);
    desk.click_on(&next);
    let ro_documents::OpenDocument::Markdown(opened) = desk.document() else {
        panic!("не открыт Markdown");
    };
    assert_eq!(
        opened.session.selection().head,
        source.find(&format!("## {next}\n")).unwrap()
    );
    assert!(!desk.document().is_dirty());
}

#[test]
fn narrow_panel_keeps_the_control_and_the_full_accessible_label() {
    let root = folder("outline-width");
    let path = root.join("tiny.md");
    let heading = "Подробный прогноз поступлений по регионам за второй квартал";
    fs::write(&path, format!("###### {heading}\n## Конец\n")).unwrap();
    let mut desk = Desk::new(&root, vec![path]);
    desk.stage.ctx.enable_accesskit();
    desk.send(ro_stage::press(219.0, 340.0));
    desk.send(ro_stage::drag(135.0, 340.0));
    desk.send(ro_stage::release(135.0, 340.0));
    let button = desk.stage.find("Aa").unwrap();
    let title = desk.stage.find("Оглавление").unwrap();
    assert!(
        title.right() < button.left() && button.right() < 140.0,
        "{title:?} {button:?}"
    );
    desk.click_on("Aa");
    desk.click_on("24 пт");
    let line = desk.stage.text_shape(heading).unwrap();
    assert!(line.galley.elided);
    let bounds = line.visual_bounding_rect();
    assert!(
        bounds.right() < 140.0 && bounds.width() > 25.0,
        "{bounds:?}"
    );
    assert!(bounds.bottom() < desk.stage.find("Конец").unwrap().top());
    let tree = desk.stage.accessibility().unwrap();
    assert!(tree.nodes.iter().any(|(_, n)| {
        n.role() == egui::accesskit::Role::ListItem && n.label() == Some(heading)
    }));
}

/// Запись настроек не удалась: на месте файла папка. Когда помеха исчезла,
/// выбранный размер записывается сам, без новой правки настроек.
#[test]
fn failed_settings_are_written_again() {
    let root = folder("settings-retry");
    let settings = root.join("settings.json");
    fs::create_dir_all(&settings).unwrap();
    let path = root.join("plan.md");
    fs::write(&path, "## Раздел 1\n").unwrap();
    let mut desk = Desk::new(&root, vec![path]);
    desk.click_on("Aa");
    desk.click_on("20 пт");
    desk.wait("сообщение о сбое записи", |desk| {
        desk.app.window().active().is_some() && !settings.is_file() && desk.sees("settings.json")
    });
    fs::remove_dir(&settings).unwrap();
    desk.wait("повторная запись настроек", |_| {
        let bytes = fs::read(&settings).unwrap_or_default();
        let data = serde_json::from_slice::<serde_json::Value>(&bytes).unwrap_or_default();
        data["outline_size"] == 20
    });
    assert!(!desk.document().is_dirty());
}

#[test]
fn thumbnails_jump_to_source_lines_without_headings() {
    let root = folder("nav-plain");
    let file = root.join("lines.md");
    let source = (1..=35)
        .map(|n| format!("Раздел номер {n}\n"))
        .collect::<String>();
    fs::write(&file, &source).unwrap();
    let mut desk = Desk::new(&root, vec![file]);
    desk.choose("Миниатюры");
    desk.click_on("Строка 13");
    let ro_documents::OpenDocument::Markdown(own) = desk.document() else {
        panic!()
    };
    assert_eq!(
        own.session.selection().head,
        source.find("Раздел номер 13").unwrap()
    );
    assert!(!desk.document().is_dirty());
    desk.choose("Кратко");
    assert!(desk.stage.find("Строка 13").is_none());
    assert!(desk.sees("Здесь появятся заголовки"));
}

#[test]
fn pdf_thumbnail_click_targets_the_page_without_changing_zoom() {
    let root = folder("nav-pdf-jump");
    let file = root.join("pages.pdf");
    fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic/F01.pdf"),
        &file,
    )
    .unwrap();
    let mut desk = Desk::new(&root, vec![file]);
    let zoom = desk.app.window().active().unwrap().zoom();
    let second = desk.stage.find("Страница 2").unwrap();
    desk.tap(105., second.center().y - 90.);
    desk.wait("прокрутка ко второй странице", |d| d.sees("Страница 2 из"));
    for _ in 0..15 {
        desk.send(vec![]);
    }
    let ro_documents::OpenDocument::Pdf(own) = desk.document() else {
        panic!()
    };
    assert_eq!(own.session.selection().page, 1);
    assert_eq!(desk.app.window().active().unwrap().zoom(), zoom);
    assert!(!desk.document().is_dirty());
}
