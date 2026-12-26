//! Статистика в левом нижнем углу Writer.
use egui::{Event, Key, Modifiers, PointerButton};
use ro_stage::text;

use crate::desk::{COMMAND, Desk, folder};

#[test]
fn word_count_follows_selection_preserves_it_and_updates_after_undo() {
    let mut desk = Desk::new(&folder("writer-count"), Vec::new());
    desk.press(Key::N, COMMAND);
    let pos = desk.stage.find("Страница 1 из 1").unwrap();
    let words = desk.stage.find("Число слов: 0").unwrap();
    let chars = desk.stage.find("0 зн.").unwrap();
    assert!(pos.left() < 30. && pos.bottom() > 766.);
    assert!(pos.right() < words.left() && words.right() < chars.left());
    desk.click_on("0 зн.");
    assert!(desk.sees("Страницы\n1\nСлов\n0\nЗнаков (без пробелов)\n0\nЗнаков (с пробелами)\n0\nАбзацев\n0\nСтрок\n0\n"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(!desk.document().is_dirty());

    desk.send(text("Раз два три."));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(text("Тест — по-русски 37,5!"));
    desk.click_on("Число слов: 6");
    assert!(desk.sees("Страницы\n1\nСлов\n6\nЗнаков (без пробелов)\n29\nЗнаков (с пробелами)\n34\nАбзацев\n2\nСтрок\n3\n"));
    desk.click_on("Закрыть");
    desk.press(Key::Home, Modifiers::SHIFT);
    assert!(desk.sees("Слово 3 из 6"));
    desk.click_on("22 из 34 зн.");
    assert!(desk.sees("Страницы\n1\nСлов\n3\nЗнаков (без пробелов)\n19\nЗнаков (с пробелами)\n22\nАбзацев\n1\nСтрок\n1\n"));
    desk.press(Key::Escape, Modifiers::NONE);
    desk.send(text("Итог"));
    assert!(desk.sees("Число слов: 4"));
    assert!(desk.sees("16 зн."));
    desk.press(Key::Z, COMMAND);
    assert!(desk.sees("Слово 3 из 6"));
    assert!(desk.sees("22 из 34 зн."));
}

#[test]
fn word_count_compact_controls_and_menu_keep_a_way_back_to_statistics() {
    let mut desk = Desk::sized(560., 600., &folder("writer-count-compact"), Vec::new());
    desk.press(Key::N, COMMAND);
    let place = desk.stage.find("0 сл.").unwrap().center();
    let chars = desk.stage.find("0 зн.").unwrap();
    let zoom = desk.stage.find("100 %").unwrap();
    assert!(place.x < chars.left() && chars.right() < zoom.left() && zoom.right() < 560.);
    let button = |pressed| Event::PointerButton {
        pos: place,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    desk.send(vec![
        Event::PointerMoved(place),
        button(true),
        button(false),
    ]);
    assert!(desk.sees("Настройка строки состояния"));
    desk.click_on("Число знаков (с пробелами)");
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(!desk.sees("0 зн."));
    desk.click_on("0 сл.");
    assert!(desk.sees("Включая колонтитулы"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(!desk.sees("Включая колонтитулы"));
    desk.open_commands();
    desk.send(text("число слов"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(desk.sees("Статистика:"));
    assert!(!desk.document().is_dirty());
}
