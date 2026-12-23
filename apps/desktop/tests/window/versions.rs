//! История версий: окно помещается на экране, версия возвращается.

use std::fs;

use egui::{Event, Key, Modifiers};
use ro_stage::click;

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
    desk.send(vec![Event::Text("Версии и сравнение".to_owned())]);
    desk.press(Key::Enter, Modifiers::NONE);
    // Выбрана последняя версия, она равна документу.
    desk.wait("сравнение версий", |desk| {
        desk.sees("Текст и формулы одинаковы")
    });
    for label in ["Версии «Заметка.md»", "Вернуть версию", "Закрыть"]
    {
        let rect = desk.stage.find(label).unwrap();
        let is_inside = rect.top() >= 0.0 && rect.bottom() <= 800.0;
        assert!(is_inside, "{label}: {rect:?}");
    }
    // Прежняя версия стоит строкой ниже последней, а та — ниже журнала.
    let text = desk.stage.text();
    let time = text.lines().find(|line| line.starts_with("20")).unwrap();
    let [journal, last] =
        ["Правки с открытия", time].map(|label| desk.stage.find(label).unwrap().center());
    desk.send(click(last.x, last.y * 2.0 - journal.y));
    desk.wait("отличие версии", |desk| desk.sees("Сейчас"));
    desk.click_on("Вернуть версию");
    desk.wait("возврат версии", |desk| {
        desk.document().write().unwrap() == "один\n".as_bytes()
    });
    // Файл меняет только сохранение.
    assert_eq!(fs::read_to_string(&path).unwrap(), "одиндва\n");
}
