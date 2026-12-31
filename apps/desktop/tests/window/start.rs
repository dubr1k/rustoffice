//! Компактные списки, раскрытие и восстановление нескольких черновиков.
use super::desk::{Desk, folder};
use ro_storage::{Draft, Drafts};
use std::fs;

fn drafts(test: &str, count: usize) -> Desk {
    let dir = folder(test);
    let list = Drafts::open(&dir.join("drafts")).unwrap();
    for i in 1..=count {
        let draft = Draft {
            id: format!("d-{i}"),
            title: format!("Заметка {i}.md"),
            extension: "md".into(),
            source: None,
            source_revision: None,
            revision: String::new(),
            saved_at: 100 - i as u64,
        };
        list.save(draft, format!("Текст {i}").as_bytes()).unwrap();
    }
    Desk::new(&dir, vec![])
}

#[test]
fn drafts_can_be_picked_across_collapsed_rows() {
    let mut desk = drafts("start-draft-selection", 5);
    assert!(desk.sees("Заметка 2.md") && !desk.sees("Заметка 3.md"));
    desk.choose("Выбрать «Заметка 1.md»");
    desk.click_on("Показать все (5) ▾");
    assert!(desk.sees("Заметка 5.md"), "{}", desk.stage.text());
    desk.choose("Выбрать «Заметка 5.md»");
    desk.click_on("Свернуть ▴");
    assert!(!desk.sees("Заметка 5.md"));
    desk.click_on("Восстановить (2)");
    desk.wait("две копии", |desk| {
        desk.app.window().tabs().len() == 2
    });
    let titles: Vec<_> = desk
        .app
        .window()
        .tabs()
        .iter()
        .map(|tab| {
            assert!(tab.document.is_dirty());
            tab.name.as_str()
        })
        .collect();
    assert_eq!(
        titles,
        [
            "Заметка 1 (восстановлено).md",
            "Заметка 5 (восстановлено).md"
        ]
    );
}

#[test]
fn restore_all_includes_hidden_drafts_and_keeps_backing_files() {
    let mut desk = drafts("start-all-drafts", 6);
    desk.click_on("Восстановить все");
    desk.wait("шесть вкладок", |desk| {
        desk.app.window().tabs().len() == 6
    });
    assert!(
        desk.app
            .window()
            .tabs()
            .iter()
            .all(|tab| tab.document.is_dirty())
    );
    drop(desk);
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("start-all-drafts/drafts");
    assert_eq!(Drafts::open(&path).unwrap().list().len(), 6);
}

#[test]
fn draft_deletion_requires_confirmation() {
    let mut desk = drafts("start-draft-removal", 1);
    desk.click_on("Удалить");
    assert!(desk.sees("Удалить черновик"));
    desk.click_on("Отмена");
    assert!(desk.sees("Заметка 1.md"));
    desk.click_on("Удалить");
    desk.press(egui::Key::Escape, egui::Modifiers::NONE);
    assert!(desk.sees("Заметка 1.md"));
    desk.click_on("Удалить");
    desk.click_on("Удалить черновик");
    assert!(!desk.sees("Заметка 1.md"));
}

#[test]
fn files_expand_search_switch_tabs_and_keep_history() {
    let dir = folder("start-history-list");
    let files: Vec<_> = (1..=12)
        .map(|i| {
            serde_json::json!({
                "path":format!("/Архив/План-{i}.docx"),
                "is_favorite":i>10,
                "opened_at":0
            })
        })
        .collect();
    fs::write(
        dir.join("files.json"),
        serde_json::json!({"files":files}).to_string(),
    )
    .unwrap();
    let mut desk = Desk::new(&dir, vec![]);
    assert!(desk.sees("План-4.docx") && !desk.sees("План-5.docx"));
    desk.click_on("Избранное  2");
    assert!(desk.sees("План-12.docx") && !desk.sees("План-1.docx"));
    desk.click_on("Недавние  10");
    desk.click_on("Показать все (10) ▾");
    assert!(desk.sees("План-5.docx"));
    desk.click_on("Найти по имени или папке");
    desk.send(ro_stage::text("план-9"));
    assert!(
        desk.sees("План-9.docx") && !desk.sees("План-1.docx"),
        "{}",
        desk.stage.text()
    );
    desk.click_on("Свернуть ▴");
    desk.choose("Настроить список");
    desk.click_on("6");
    assert!(desk.sees("План-6.docx") && !desk.sees("План-7.docx"));
    drop(desk);
    let desk = Desk::new(&dir, vec![]);
    assert!(desk.sees("План-6.docx") && desk.sees("Показать все (10)"));
}

#[test]
fn an_unreadable_draft_does_not_block_the_rest() {
    let mut desk = drafts("start-draft-failure", 3);
    let path = std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("start-draft-failure/drafts");
    let victim = fs::read_dir(&path)
        .unwrap()
        .flatten()
        .find(|f| {
            f.file_name().to_string_lossy().starts_with("d-2.")
                && f.path().extension().is_some_and(|ext| ext == "draft")
        })
        .unwrap();
    // После показа списка один файл перестал читаться.
    fs::write(victim.path(), b"invalid").unwrap();
    desk.click_on("Восстановить все");
    desk.wait("последняя вкладка", |desk| {
        desk.app.window().tabs().len() == 2
    });
    assert_eq!(
        desk.app.window().tabs()[1].name,
        "Заметка 3 (восстановлено).md"
    );
    assert!(desk.sees("Заметка 2.md"), "{}", desk.stage.text());
    assert!(path.join("d-2.json").exists());
}

#[test]
fn folders_use_one_column_for_different_dates_and_wrap_in_narrow_windows() {
    let dir = folder("start-folder-columns");
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_secs();
    let folders = [
        "/Users/demo/Downloads".to_owned(),
        "/Users/demo/Documents".to_owned(),
        format!("/Users/demo/Projects/{}/Sources", "ДлинноеИмя".repeat(5)),
    ];
    let files: Vec<_> = folders
        .iter()
        .enumerate()
        .map(|(i, path)| {
            serde_json::json!({
                "path": format!("{path}/Report-{i}.pdf"),
                "opened_at": now-[21*3600,2*86400,60][i],
            })
        })
        .collect();
    fs::write(
        dir.join("files.json"),
        serde_json::json!({"files":files}).to_string(),
    )
    .unwrap();
    for width in [1280., 560., 360.] {
        let desk = Desk::sized(width, 1500., &dir, vec![]);
        let mut left = None;
        for (i, path) in folders.iter().enumerate() {
            let folder = desk
                .stage
                .text_shape(path)
                .unwrap_or_else(|| panic!("нет пути {path}"));
            let label = desk.stage.text_shape(&format!("Report-{i}.pdf")).unwrap();
            assert!(!folder.galley.elided);
            assert!((folder.pos.x - *left.get_or_insert(folder.pos.x)).abs() < 0.5);
            let area = folder.galley.rect.translate(folder.pos.to_vec2());
            let name = label.galley.rect.translate(label.pos.to_vec2());
            if width > 1000. {
                assert!(area.left() > name.right());
            } else {
                assert!(area.top() >= name.bottom());
            }
            assert!(area.right() < width - 60.);
            if i == 2 {
                assert!(folder.galley.rows.len() > 1);
            }
        }
    }
}
