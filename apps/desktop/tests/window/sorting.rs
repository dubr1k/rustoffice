//! Сортировка таблицы из контекстного меню и списка команд.

use std::fs;

use egui::{Event, Key, Modifiers, PointerButton};
use ro_documents::{DocumentKind, OpenDocument};
use ro_i18n::Language;
use ro_stage::text;

use crate::desk::{COMMAND, Desk, file, folder, options};

/// Текст столбца A сверху вниз.
fn names(document: &OpenDocument) -> Vec<String> {
    let found = ro_commands::items(document, None, Language::Russian).unwrap();
    let column = found.into_iter().filter(|item| {
        let cell = item.at.rsplit('!').next().unwrap();
        cell.starts_with('A')
    });
    column.map(|item| item.text).collect()
}

fn wheel(distance: f32) -> Event {
    Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0.0, distance),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }
}

#[test]
fn context_menu_sorts_the_table_and_names_it() {
    let folder = folder("sorting");
    let path = file(&folder, DocumentKind::Sheets, "a.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    for (name, price) in [
        ("Товар", "Цена"),
        ("чай", "10"),
        ("сок", "30"),
        ("кофе", "20"),
    ] {
        desk.send(text(name));
        desk.press(Key::Tab, Modifiers::NONE);
        desk.send(text(price));
        desk.press(Key::Enter, Modifiers::NONE);
        desk.press(Key::Home, Modifiers::NONE);
    }
    let typed = ["Товар", "чай", "сок", "кофе"];
    assert_eq!(names(desk.document()), typed);
    let at = desk.stage.find("30").expect("нет ячейки 30").center();
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    desk.send(vec![Event::PointerMoved(at), button(true), button(false)]);
    desk.click_on("Сортировать по убыванию");
    assert_eq!(names(desk.document()), ["Товар", "сок", "кофе", "чай"]);
    let notice = "!A2:B4 по столбцу B по убыванию, заголовок на месте.";
    assert!(desk.sees(notice), "{}", desk.stage.text());
    desk.press(Key::Z, COMMAND);
    assert_eq!(names(desk.document()), typed);

    // Та же команда находится поиском, столбец прежний.
    desk.open_commands();
    desk.send(text("сортировать по возр"));
    desk.press(Key::Enter, Modifiers::NONE);
    let sorted = ["Товар", "чай", "кофе", "сок"];
    assert_eq!(names(desk.document()), sorted);
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    assert_eq!(names(&saved), sorted);
}

#[test]
fn filter_from_context_menu_and_clear_from_palette() {
    let folder = folder("filter");
    let path = file(&folder, DocumentKind::Sheets, "a.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(vec![Event::Paste(
        "Товар\tЦена\nчай\t30\nкофе\t40\nсок\t30".into(),
    )]);
    let at = desk.stage.find("40").expect("нет ячейки 40").center();
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    desk.send(vec![Event::PointerMoved(at), button(true), button(false)]);
    desk.click_on("Фильтр по значению ячейки");
    assert!(desk.sees("Фильтр A1:B4 по B"), "{}", desk.stage.text());
    assert!(!desk.sees("чай") && !desk.sees("сок") && desk.sees("кофе"));
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    assert_eq!(names(&saved), ["Товар", "чай", "кофе", "сок"]);
    let cell = ro_commands::items(&saved, Some("A2"), Language::Russian).unwrap();
    assert_eq!(cell[0].details["filtered"], true);
    desk.open_commands();
    desk.send(text("снять фильтр"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(desk.sees("чай") && !desk.sees("Фильтр A1"));
    desk.press(Key::Z, COMMAND);
    assert!(!desk.sees("чай") && desk.sees("Фильтр A1"));
}

/// Последние пункты меню выше окна доступны колесом мыши.
#[test]
fn long_context_menu_scrolls_inside_the_window() {
    let folder = folder("long-menu");
    let path = file(&folder, DocumentKind::Sheets, "a.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path]);
    desk.send(vec![Event::Paste("Товар\tЦена\nчай\t30\nкофе\t40".into())]);
    let at = desk.stage.find("кофе").expect("нет ячейки").center();
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Secondary,
        pressed,
        modifiers: Modifiers::NONE,
    };
    desk.send(vec![Event::PointerMoved(at), button(true), button(false)]);
    let menu = desk.stage.find("Вырезать");
    let menu = menu
        .unwrap_or_else(|| panic!("нет меню:\n{}", desk.stage.text()))
        .center();
    desk.send(vec![Event::PointerMoved(menu)]);
    for _ in 0..30 {
        desk.send(vec![wheel(-200.0)]);
    }
    let last = desk.stage.find("Отменить").expect("нет последнего пункта");
    assert!(last.bottom() < 800.0, "{last:?}");
    desk.click_on("Отменить");
    assert!(!desk.sees("кофе"));
}

/// Отказ относится к одной правке и после следующей удачной не нужен.
#[test]
fn refusal_leaves_after_the_next_edit() {
    let folder = folder("refusal");
    let path = file(&folder, DocumentKind::Sheets, "a.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path]);
    desk.send(vec![Event::Paste("Товар\tЦена\nчай\t30\nкофе\t40".into())]);
    let filter = |desk: &mut Desk| {
        desk.open_commands();
        desk.send(text("фильтр по значению"));
        desk.press(Key::Enter, Modifiers::NONE);
    };
    desk.click_on("Цена");
    filter(&mut desk);
    assert!(desk.sees("мешает заголовок"), "{}", desk.stage.text());
    desk.click_on("кофе");
    filter(&mut desk);
    assert!(desk.sees("Фильтр A1:B3 по A"), "{}", desk.stage.text());
    assert!(!desk.sees("мешает заголовок"));
}

#[test]
fn filter_selected_values_then_add_a_second_column() {
    let folder = folder("filter-selected");
    let path = file(&folder, DocumentKind::Sheets, "a.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(vec![Event::Paste(
        "Товар\tЦена\nчай\t30\nкофе\t40\nсок\t30\nвода\t50".into(),
    )]);
    let apply = |desk: &mut Desk| {
        desk.open_commands();
        desk.send(text("фильтр по выделенным"));
        desk.press(Key::Enter, Modifiers::NONE);
        desk.send(vec![]);
    };
    desk.click_on("чай");
    desk.press(Key::ArrowDown, Modifiers::SHIFT);
    apply(&mut desk);
    assert!(
        desk.sees("чай") && desk.sees("кофе") && !desk.sees("сок") && !desk.sees("вода"),
        "{}",
        desk.stage.text()
    );
    desk.click_on("30");
    apply(&mut desk);
    assert!(
        // Значения отбора перечисляет и панель свойств, поэтому строки
        // считаются по строке состояния.
        desk.sees("Фильтр A1:B5 по A, B · скрыто строк 3") && desk.sees("чай"),
        "{}",
        desk.stage.text()
    );
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let cell = ro_commands::items(&saved, Some("A3"), Language::Russian).unwrap();
    assert_eq!(cell[0].details["filtered"], true);
    desk.press(Key::Z, COMMAND);
    assert!(desk.sees("кофе") && !desk.sees("сок"));
}

#[test]
fn filter_by_formula_cell_in_window() {
    let folder = folder("formula-filter");
    let path = file(&folder, DocumentKind::Sheets, "formula.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(vec![Event::Paste(
        "Товар\tЦена\tИтог\nчай\t30\t=B2*2\nкофе\t40\t=B3*2\nсок\t30\t=B4*2".into(),
    )]);
    desk.click_on("80");
    desk.open_commands();
    desk.send(text("фильтр по значению ячейки"));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(vec![]);
    assert!(
        desk.sees("кофе")
            && !desk.sees("чай")
            && !desk.sees("сок")
            && desk.sees("Фильтр A1:C4 по C"),
        "{}",
        desk.stage.text()
    );
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let cell = ro_commands::items(&saved, Some("A2"), Language::Russian).unwrap();
    assert_eq!(cell[0].details["filtered"], true);
    desk.press(Key::Z, COMMAND);
    assert!(desk.sees("чай") && desk.sees("сок"));
}

#[test]
fn filter_by_formula_chain_in_window() {
    let folder = folder("chain-filter");
    let path = file(&folder, DocumentKind::Sheets, "chain.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(vec![Event::Paste("Товар\tЦена\tСумма\tИтог\nчай\t30\t=B2*2\t=C2+1\nкофе\t40\t=B3*2\t=C3+1\nсок\t30\t=B4*2\t=C4+1".into())]);
    desk.click_on("81");
    desk.open_commands();
    desk.send(text("фильтр по значению ячейки"));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(vec![]);
    assert!(
        desk.sees("кофе")
            && !desk.sees("чай")
            && !desk.sees("сок")
            && desk.sees("Фильтр A1:D4 по D"),
        "{}",
        desk.stage.text()
    );
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let cell = ro_commands::items(&saved, Some("A2"), Language::Russian).unwrap();
    assert_eq!(cell[0].details["filtered"], true);
    desk.press(Key::Z, COMMAND);
    assert!(desk.sees("чай") && desk.sees("сок"));
}

#[test]
fn filter_month_then_year_from_window() {
    let folder = folder("calendar-filter");
    let path = file(&folder, DocumentKind::Sheets, "calendar.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(vec![Event::Paste(
        "Дата\tТовар\n06.01.2026\tчай\n25.01.2026\tкофе\n08.02.2026\tмолоко\n07.01.2025\tсок"
            .into(),
    )]);
    // Дата в узком столбце показана решётками. Выбираем её с клавиатуры.
    desk.click_on("чай");
    desk.press(Key::ArrowLeft, Modifiers::NONE);
    let apply = |desk: &mut Desk, command: &str| {
        desk.open_commands();
        desk.send(text(command));
        desk.press(Key::Enter, Modifiers::NONE);
        desk.send(vec![]);
    };
    apply(&mut desk, "фильтр по месяцу");
    assert!(
        desk.sees("чай")
            && desk.sees("кофе")
            && !desk.sees("молоко")
            && !desk.sees("сок")
            && desk.sees("A (месяц)"),
        "{}",
        desk.stage.text()
    );
    apply(&mut desk, "фильтр по году");
    assert!(
        desk.sees("молоко") && !desk.sees("сок") && desk.sees("A (год)"),
        "{}",
        desk.stage.text()
    );
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let cell = ro_commands::items(&saved, Some("A5"), Language::Russian).unwrap();
    assert_eq!(cell[0].details["filtered"], true);
    desk.press(Key::Z, COMMAND);
    assert!(desk.sees("A (месяц)") && !desk.sees("молоко"));
}

#[test]
fn filter_mixed_dates_from_window() {
    let folder = folder("mixed-filter");
    let path = file(&folder, DocumentKind::Sheets, "calendar.xlsx");
    let mut desk = Desk::new(&folder.join("state"), vec![path.clone()]);
    desk.send(vec![Event::Paste(
        "Дата\tТовар\n06.01.2026\tчай\n25.01.2026\tкофе\n08.02.2026\tмолоко\n07.01.2025\tсок\n07.01.2027\tсыр\n08.01.2027\tмасло"
            .into(),
    )]);
    desk.click_on("чай");
    desk.press(Key::ArrowLeft, Modifiers::NONE);
    let apply = |desk: &mut Desk, key: Key| {
        desk.open_commands();
        desk.send(text("смешанный фильтр дат"));
        desk.press(Key::Enter, Modifiers::NONE);
        desk.send(vec![]);
        desk.send(text("2025, 2026-01, 2027-01-07"));
        desk.press(key, Modifiers::NONE);
        desk.send(vec![]);
    };
    apply(&mut desk, Key::Escape);
    assert!(desk.sees("молоко") && desk.sees("масло"));
    apply(&mut desk, Key::Enter);
    assert!(
        desk.sees("чай")
            && desk.sees("кофе")
            && desk.sees("сок")
            && desk.sees("сыр")
            && !desk.sees("молоко")
            && !desk.sees("масло")
            && desk.sees("A (периоды)"),
        "{}",
        desk.stage.text()
    );
    desk.press(Key::S, COMMAND);
    desk.wait("сохранение", |desk| !desk.document().is_dirty());
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let cell = ro_commands::items(&saved, Some("A7"), Language::Russian).unwrap();
    assert_eq!(cell[0].details["filtered"], true);
    desk.press(Key::Z, COMMAND);
    assert!(desk.sees("молоко") && desk.sees("масло"));
}

#[test]
fn palette_keeps_manual_scroll_until_keyboard_navigation() {
    let mut desk = Desk::new(&folder("palette-wheel"), Vec::new());
    desk.open_commands();
    let first = "Новый документ";
    let at = desk.stage.find(first).unwrap().center();
    let hint = desk.stage.find("Найти команду").unwrap();
    assert!((hint.left() - desk.stage.find(first).unwrap().left()).abs() < 4.0);
    desk.send(vec![Event::PointerMoved(at), wheel(-390.0)]);
    let settle = |desk: &mut Desk| {
        for _ in 0..15 {
            desk.send(vec![]);
        }
    };
    settle(&mut desk);
    assert!(!desk.sees(first));
    desk.press(Key::ArrowDown, Modifiers::NONE);
    settle(&mut desk);
    assert!(desk.sees("Новая таблица"));
    desk.send(vec![wheel(-390.0)]);
    settle(&mut desk);
    assert!(!desk.sees("Новая таблица"));
    desk.send(text("новый документ"));
    assert!(desk.sees(first));
}

#[test]
fn palette_expands_after_a_single_result() {
    let mut desk = Desk::new(&folder("palette-height"), Vec::new());
    desk.open_commands();
    desk.send(text("тёмная тема"));
    assert!(desk.sees("Тёмная тема"));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.open_commands();
    assert!(desk.sees("Новый LaTeX"));
}
