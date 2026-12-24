//! История версий: окно помещается на экране, версия возвращается.

use std::fs;

use egui::{Event, Key, Modifiers};

use super::desk::{COMMAND, Desk, folder};

#[test]
fn a_version_is_restored_from_a_window_that_fits_the_screen() {
    let root = folder("versions");
    let path = root.join("Заметка.md");
    fs::write(&path, "один\n").unwrap();
    let mut desk = Desk::new(&root.join("state"), vec![path.clone()]);
    desk.press(Key::End, Modifiers::NONE);
    desk.send(vec![Event::Text("два".to_owned())]);
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());

    desk.open_commands();
    desk.send(vec![Event::Text("История версий".to_owned())]);
    desk.press(Key::Enter, Modifiers::NONE);
    // Сохранённое состояние совпадает с текущим. Сразу видна предыдущая версия.
    desk.wait("панель", |desk| desk.sees("Текущая версия"));
    desk.click_on("Сравнить");
    desk.wait("сравнение версий", |desk| {
        desk.sees("Сейчас")
    });
    for label in ["Версии «Заметка.md»", "Восстановить…", "Закрыть"]
    {
        let rect = desk.stage.find(label).unwrap();
        let is_inside = rect.top() >= 0.0 && rect.bottom() <= 800.0;
        assert!(is_inside, "{label}: {rect:?}");
    }
    assert!(desk.sees("Текущая версия"));
    desk.click_on("Закрыть");
    desk.click_on("Восстановить…");
    assert!(desk.sees("Текущий вариант останется в истории"));
    desk.click_on("Отмена");
    assert!(!desk.document().is_dirty());
    desk.click_on("Восстановить…");
    desk.click_on("Восстановить");
    desk.wait("возврат версии", |desk| {
        desk.document().write().unwrap() == "один\n".as_bytes()
    });
    // Файл меняет только сохранение.
    assert_eq!(fs::read_to_string(&path).unwrap(), "одиндва\n");
}

#[test]
fn returning_preserves_unsaved_work_and_the_named_version_after_reopening() {
    let root = folder("versions-unsaved");
    let path = root.join("План.md");
    let state = root.join("state");
    fs::write(&path, "План\n").unwrap();
    let mut desk = Desk::new(&state, vec![path.clone()]);
    desk.open_commands();
    desk.send(vec![Event::Text("История версий".to_owned())]);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.wait("пустая история", |desk| {
        desk.sees("Версий пока нет")
    });
    desk.click_on("Сохранить версию");
    desk.click_on("Например, «До правок»");
    desk.send(vec![Event::Text("Перед проверкой".into())]);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.wait("названная версия", |desk| {
        desk.sees("Перед проверкой") && !desk.sees("Название версии")
    });
    desk.choose("Закрыть историю версий");
    desk.press(Key::End, Modifiers::NONE);
    desk.send(vec![Event::Text(" на март".into())]);
    assert!(desk.document().is_dirty());
    desk.open_commands();
    desk.send(vec![Event::Text("История версий".to_owned())]);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.wait("история", |desk| desk.sees("Восстановить…"));
    desk.click_on("Восстановить…");
    assert!(desk.sees("Перед проверкой"));
    desk.click_on("Восстановить");
    desk.wait("возврат", |desk| {
        desk.document().write().unwrap() == "План\n".as_bytes()
    });
    assert_eq!(fs::read_to_string(&path).unwrap(), "План\n");
    drop(desk);
    let versions = ro_storage::Versions::open(&state.join("versions")).unwrap();
    let list = versions.list(&path);
    assert_eq!(list.len(), 2);
    assert_eq!(list[1].name.as_deref(), Some("Перед проверкой"));
    assert_eq!(
        versions.load(&path, &list[0]).unwrap(),
        "План на март\n".as_bytes()
    );
}

#[test]
fn editing_and_saving_with_the_panel_open_refreshes_the_list() {
    let root = folder("versions-live");
    let path = root.join("План.md");
    fs::write(&path, "План\n").unwrap();
    let mut desk = Desk::sized(800., 600., &root.join("state"), vec![path.clone()]);
    desk.choose("История версий");
    desk.wait("пустая история", |desk| {
        desk.sees("Версий пока нет")
    });
    desk.press(Key::End, Modifiers::NONE);
    desk.send(vec![Event::Text(" на март".into())]);
    desk.send(vec![]);
    assert!(desk.sees("Есть несохранённые правки"));
    desk.press(Key::S, COMMAND);
    desk.wait("обновлённая история", |desk| {
        desk.sees("Текущая версия")
    });
    assert_eq!(fs::read_to_string(path).unwrap(), "План на март\n");
    desk.click_on("С названием");
    assert!(desk.sees("Пока нет версий с названием"));
    desk.click_on("Все");
    assert!(desk.sees("Сохранённая версия"));
    desk.click_on("Открыть копию");
    desk.wait("копия", |desk| desk.app.window().tabs().len() == 2);
    assert_eq!(desk.document().write().unwrap(), "План\n".as_bytes());
    assert!(desk.sees("Сохранить документ…"));
}
