//! Незаконченный ввод: формула с ошибкой, число в поле размера, быстрые
//! нажатия. Он не пропадает и не попадает в чужое место.

use super::desk::{COMMAND, Desk, file, folder, options};
use super::fields::{NOTE, click_named, copy, mark, notes, open, place, write_note};
use egui::accesskit::{Action, ActionRequest, NodeId, Role, TreeId};
use egui::{Event, Key, Modifiers};
use ro_calc::{Cell, CellKey, Value};
use ro_documents::{DocumentKind, OpenDocument};
use ro_stage::{click, key, text};
use std::fs;
use std::path::{Path, PathBuf};

fn report(root: &Path, name: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/monthly-report/ru")
        .join(name);
    let path = root.join(name);
    fs::copy(source, &path).unwrap();
    path
}

fn cell(desk: &Desk, tab: usize, row: u32) -> Value {
    let OpenDocument::Sheets(opened) = &desk.app.window().tabs()[tab].document else {
        panic!("не Sheets");
    };
    let book = &opened.session.model().book;
    book.value(CellKey::new(book.sheets()[0].id, Cell::new(row, 0)))
}

fn book(name: &str) -> Desk {
    let mut desk = Desk::new(&folder(name), Vec::new());
    desk.stage.ctx.enable_accesskit();
    desk.click_on("Таблица");
    desk
}

#[test]
fn tab_cross_keeps_a_broken_formula() {
    let mut desk = book("broken-cross");
    desk.send(text("=1+"));
    click_named(&mut desk, Role::Button, "Закрыть «");
    assert_eq!(desk.app.window().tabs().len(), 1);
    assert!(desk.sees("=1+"));
    // Закрыть можно, отменив ввод.
    desk.press(Key::Escape, Modifiers::NONE);
    click_named(&mut desk, Role::Button, "Закрыть «");
    assert!(desk.app.window().tabs().is_empty());
}

#[test]
fn broken_formula_in_another_tab_keeps_the_window() {
    let mut desk = book("broken-other-tab");
    desk.send(text("=1+"));
    desk.press(Key::N, COMMAND);
    assert_eq!(desk.app.window().tabs().len(), 2);
    assert!(!desk.close_window());
    // Окно показывает ячейку, которая не даёт закрыть.
    desk.send(Vec::new());
    assert!(desk.sees("=1+"), "{}", desk.stage.text());
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(desk.close_window());
}

#[test]
fn formula_waiting_for_a_reference_is_not_lost() {
    let root = folder("broken-other-sheet");
    let path = report(&root, "book.xlsx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    desk.stage.ctx.enable_accesskit();
    for _ in 0..4 {
        desk.press(Key::ArrowDown, Modifiers::NONE);
    }
    desk.send(text("=1+"));
    click_named(&mut desk, Role::Button, "Итоги");
    desk.press(Key::W, COMMAND);
    assert_eq!(desk.app.window().tabs().len(), 1);
    assert!(desk.sees("=1+"), "{}", desk.stage.text());
    desk.press(Key::Escape, Modifiers::NONE);
    // Готовая ссылка на другой лист записывается, и вкладка спрашивает о ней.
    desk.send(text("="));
    click_named(&mut desk, Role::Button, "Итоги");
    desk.click_on("37,5");
    desk.press(Key::W, COMMAND);
    desk.send(Vec::new());
    assert!(
        desk.sees("Несохранённые правки пропадут."),
        "{}",
        desk.stage.text()
    );
    assert_eq!(cell(&desk, 0, 4), Value::Number(37.5));
    // Отмена возвращает к ячейке, а не на лист, где выбирали ссылку.
    desk.press(Key::Escape, Modifiers::NONE);
    desk.press(Key::Z, COMMAND);
    assert_eq!(cell(&desk, 0, 4), Value::Blank);
    let OpenDocument::Sheets(opened) = desk.document() else {
        panic!("активен не Sheets");
    };
    let first = opened.session.model().book.sheets()[0].id;
    assert_eq!(opened.session.selection().sheet, first);
}

#[test]
fn symbols_around_the_save_keys_are_kept() {
    let mut desk = book("same-frame");
    desk.send(text("4"));
    // Кадр был долгим: цифра и команда пришли вместе. Клавиша новой вкладки не
    // открывает системное окно.
    desk.send([text("5"), key(Key::N, COMMAND)].concat());
    assert_eq!(cell(&desk, 0, 0), Value::Number(45.0));

    let root = folder("note-same-frame");
    let path = copy(&root, "a.pdf");
    let mut desk = open(&root, vec![path.clone()]);
    mark(&mut desk, 1);
    write_note(&mut desk);
    // Набор не останавливается ни на кадр.
    desk.stage
        .frame([text(" 1"), key(Key::S, COMMAND)].concat(), |ui| {
            desk.app.show(ui);
        });
    for symbol in ["2", "3", "4", "5"] {
        desk.stage.frame(text(symbol), |ui| desk.app.show(ui));
    }
    desk.send(Vec::new());
    assert_eq!(notes(&desk, 0), [format!("{NOTE} 12345")]);
}

#[test]
fn undo_does_not_bring_text_of_another_place() {
    let root = folder("note-foreign-undo");
    let mut desk = open(&root, vec![copy(&root, "a.pdf")]);
    mark(&mut desk, 1);
    write_note(&mut desk);
    // Отмена в поле считает набор законченным после паузы.
    for _ in 0..15 {
        desk.send(Vec::new());
    }
    mark(&mut desk, 3);
    click_named(&mut desk, Role::MultilineTextInput, "Текст пометки");
    desk.press(Key::Z, COMMAND);
    assert_eq!(notes(&desk, 0), [NOTE, ""]);

    let mut desk = book("cell-foreign-undo");
    desk.send(text("чужое"));
    for _ in 0..15 {
        desk.send(Vec::new());
    }
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(text("7"));
    for _ in 0..3 {
        desk.press(Key::Z, COMMAND);
    }
    desk.press(Key::Enter, Modifiers::NONE);
    assert_ne!(cell(&desk, 0, 1), Value::Text("чужое".into()));
}

/// Презентация отчёта с выбранным заголовком первого слайда.
fn deck(name: &str) -> Desk {
    let root = folder(name);
    let path = report(&root, "deck.pptx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    desk.send(click(615.0, 360.0));
    assert!(desk.sees("Слева, см"), "{}", desk.stage.text());
    desk
}

/// Место первой фигуры первого слайда в сотых долях сантиметра и её текст.
fn title(desk: &Desk) -> (i64, i64, String) {
    let OpenDocument::Slides(opened) = desk.document() else {
        panic!("активен не Slides");
    };
    let shape = &opened.session.model().slides[0].shapes[0];
    let text = shape.text.as_ref().unwrap();
    let text: String = text.iter().map(|part| part.text()).collect();
    let hundredths = |value: i64| (value as f64 / 3600.0).round() as i64;
    (hundredths(shape.frame.x), hundredths(shape.frame.y), text)
}

#[test]
fn size_being_typed_survives_a_hidden_panel() {
    let mut desk = deck("size-toggle");
    let (_, top, words) = title(&desk);
    desk.click_on("4,233333");
    desk.send(text("5"));
    // Панель свойств исчезает вместе с полем.
    let inspector = ro_shell::Command::Toggle(ro_shell::Panel::Inspector);
    let keys = ro_shell::shortcut(&inspector).unwrap();
    let modifiers = Modifiers {
        shift: keys.shift,
        alt: keys.alt,
        ..COMMAND
    };
    desk.press(Key::from_name(keys.key).unwrap(), modifiers);
    assert!(!desk.sees("Слева, см"));
    assert_eq!(title(&desk), (500, top, words));
}

#[test]
fn tab_key_moves_between_size_fields() {
    let mut desk = deck("size-tab");
    let (_, _, words) = title(&desk);
    desk.click_on("4,233333");
    desk.send(text("5"));
    desk.press(Key::Tab, Modifiers::NONE);
    desk.send(text("7"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(title(&desk), (500, 700, words));
}

#[test]
fn size_being_typed_survives_a_tap_on_another_slide() {
    let mut desk = deck("size-strip");
    let (_, top, words) = title(&desk);
    desk.click_on("4,233333");
    desk.send(text("5"));
    desk.click_on("Что сделано");
    let OpenDocument::Slides(opened) = desk.document() else {
        panic!("активен не Slides");
    };
    let model = opened.session.model();
    assert_eq!(opened.session.selection().slide, model.slides[1].id);
    assert_eq!(title(&desk), (500, top, words));
}

/// Сноска и примечание ждут кнопки в панели: закрытие спрашивает о них.
#[test]
fn typed_note_and_comment_are_not_dropped_silently() {
    let root = folder("note-closing");
    let kinds = [
        (DocumentKind::Writer, "a.docx", Key::F),
        (DocumentKind::Writer, "b.docx", Key::M),
        (DocumentKind::Sheets, "c.xlsx", Key::M),
        (DocumentKind::Slides, "d.pptx", Key::M),
    ];
    for (kind, name, button) in kinds {
        let path = file(&root, kind, name);
        let mut desk = Desk::tall(&root.join("state"), vec![path]);
        desk.press(button, COMMAND | Modifiers::ALT);
        desk.send(Vec::new());
        desk.send(text("Данные склада"));
        desk.press(Key::W, COMMAND);
        desk.send(Vec::new());
        assert!(
            desk.sees("Закрыть без недописанного?"),
            "{name}: {}",
            desk.stage.text()
        );
        desk.press(Key::Escape, Modifiers::NONE);
        assert!(desk.sees("Данные склада"), "{name}");
        assert!(!desk.close_window(), "{name}");
        desk.send(Vec::new());
        desk.press(Key::Escape, Modifiers::NONE);
        desk.press(Key::W, COMMAND);
        desk.send(Vec::new());
        desk.click_on("Закрыть");
        assert!(desk.app.window().tabs().is_empty(), "{name}");
    }
}

#[test]
fn unfinished_equation_is_not_dropped_silently() {
    let root = folder("equation-closing");
    let path = root.join("formulas.docx");
    fs::write(&path, ro_fixtures::equations()).unwrap();
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    desk.click_on("b");
    let label = desk.stage.find("Запись как в LaTeX").unwrap();
    desk.send(click(label.left() + 20.0, label.bottom() + 14.0));
    desk.press(Key::A, COMMAND);
    desk.send(text(r"\frac{a}{"));
    desk.press(Key::W, COMMAND);
    desk.send(Vec::new());
    assert_eq!(desk.app.window().tabs().len(), 1);
    assert!(
        desk.sees("Закрыть без недописанного?"),
        "{}",
        desk.stage.text()
    );
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(desk.sees(r"\frac{a}{"), "{}", desk.stage.text());
    assert!(!desk.close_window());
    desk.send(Vec::new());
    assert!(desk.sees("Закрыть без недописанного?"));
    desk.press(Key::Escape, Modifiers::NONE);
    desk.press(Key::W, COMMAND);
    desk.send(Vec::new());
    desk.click_on("Закрыть");
    assert!(desk.app.window().tabs().is_empty());
}

/// Программа чтения с экрана нажимает кнопку, не трогая фокус.
#[test]
fn button_pressed_by_a_screen_reader_waits_for_the_field() {
    let root = folder("cell-screen-reader");
    let path = report(&root, "book.xlsx");
    let mut desk = Desk::new(&root.join("state"), vec![path.clone()]);
    desk.stage.ctx.enable_accesskit();
    desk.press(Key::ArrowDown, Modifiers::NONE);
    desk.send(text("4"));
    let tree = desk.stage.accessibility().expect("нет дерева AccessKit");
    let mut nodes = tree.nodes.iter();
    let save = nodes.find(|(_, node)| {
        node.role() == Role::Button && node.label().is_some_and(|l| l.starts_with("Сохранить"))
    });
    let target: NodeId = save.expect("нет кнопки").0;
    desk.send(vec![Event::AccessKitActionRequest(ActionRequest {
        action: Action::Click,
        target_tree: TreeId::ROOT,
        target_node: target,
        data: None,
    })]);
    desk.wait("запись", |desk| !desk.document().is_dirty());
    assert_eq!(cell(&desk, 0, 1), Value::Number(4.0));
    let saved = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let OpenDocument::Sheets(opened) = saved else {
        panic!("не Sheets");
    };
    let book = &opened.session.model().book;
    let value = book.value(CellKey::new(book.sheets()[0].id, Cell::new(1, 0)));
    assert_eq!(value, Value::Number(4.0));
}

#[test]
fn repeated_save_keys_do_not_report_a_foreign_change() {
    let root = folder("save-twice");
    let path = report(&root, "report.docx");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    for word in ["раз ", "два ", "три "] {
        desk.stage
            .frame([text(word), key(Key::S, COMMAND)].concat(), |ui| {
                desk.app.show(ui);
            });
    }
    desk.wait("запись", |desk| !desk.document().is_dirty());
    assert!(!desk.sees("не сохранён"), "{}", desk.stage.text());
}

/// Вопрос открыт поверх ячейки с ошибкой: клавиши принадлежат вопросу.
#[test]
fn question_above_a_broken_formula_takes_the_keys() {
    let root = folder("broken-question");
    let path = report(&root, "book.xlsx");
    let mut desk = Desk::new(&root.join("state"), vec![path.clone()]);
    desk.press(Key::ArrowDown, Modifiers::NONE);
    desk.send(text("4"));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.send(text("=1+"));
    fs::write(&path, "чужое").unwrap();
    desk.press(Key::S, COMMAND);
    desk.wait("отказ", |desk| desk.sees("«book.xlsx» не сохранён"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(!desk.sees("«book.xlsx» не сохранён"));
    assert!(desk.sees("=1+"), "{}", desk.stage.text());
}

#[test]
fn size_field_takes_a_number() {
    let mut desk = deck("size-control");
    let (_, top, words) = title(&desk);
    desk.click_on("4,233333");
    desk.send(text("5"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(title(&desk), (500, top, words));
}

/// После сохранения набор продолжается в том же поле, а не в документе.
#[test]
fn save_keys_leave_a_size_field_active() {
    let mut desk = deck("size-save");
    let (_, top, words) = title(&desk);
    desk.click_on("4,233333");
    desk.send(text("5"));
    desk.press(Key::S, COMMAND);
    desk.wait("запись", |desk| !desk.document().is_dirty());
    assert_eq!(title(&desk), (500, top, words.clone()));
    desk.press(Key::A, COMMAND);
    desk.send(text("7"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(title(&desk), (700, top, words));
}

#[test]
fn save_keys_leave_an_equation_field_active() {
    let root = folder("equation-save");
    let path = root.join("formulas.docx");
    fs::write(&path, ro_fixtures::equations()).unwrap();
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    desk.click_on("b");
    let label = desk.stage.find("Запись как в LaTeX").unwrap();
    desk.send(click(label.left() + 20.0, label.bottom() + 14.0));
    desk.press(Key::A, COMMAND);
    desk.send(text(r"\frac{a}{b}"));
    let before = desk.writer_text();
    desk.press(Key::S, COMMAND);
    desk.wait("запись", |desk| !desk.document().is_dirty());
    desk.press(Key::End, Modifiers::NONE);
    desk.send(text("+c"));
    assert_eq!(desk.writer_text(), before);
    assert!(desk.sees(r"\frac{a}{b}+c"), "{}", desk.stage.text());
}

/// Закрыли мышью соседнюю вкладку и продолжили набор.
#[test]
fn closing_a_neighbour_returns_the_keyboard() {
    let mut desk = book("close-neighbour");
    desk.press(Key::N, COMMAND);
    desk.send(text("раз"));
    let (x, y) = place(&desk, Role::Button, "Закрыть «Без названия.xlsx");
    desk.tap(x, y);
    assert_eq!(desk.app.window().tabs().len(), 1);
    desk.send(text(" два"));
    assert_eq!(desk.writer_text(), "раз два");
}

/// Кнопки у строки формул нажимают настоящей мышью.
#[test]
fn formula_bar_buttons_do_what_they_say() {
    let mut desk = book("bar-buttons");
    desk.send(text("5"));
    let (x, y) = place(&desk, Role::Button, "Отменить ввод");
    desk.tap(x, y);
    assert_eq!(cell(&desk, 0, 0), Value::Blank);
    assert!(!desk.document().is_dirty());
    // Клавиатура у сетки, и новой правки щелчок не начал.
    desk.send(text("6"));
    let (x, y) = place(&desk, Role::Button, "Записать");
    desk.tap(x, y);
    assert_eq!(cell(&desk, 0, 0), Value::Number(6.0));
    desk.press(Key::ArrowDown, Modifiers::NONE);
    desk.send(text("7"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(cell(&desk, 0, 1), Value::Number(7.0));
}

/// Команда не нашла себе места ввода: клавиатура возвращается документу.
#[test]
fn keyboard_returns_after_a_closed_list_of_commands() {
    let mut desk = book("palette-twice");
    desk.send(text("5"));
    desk.open_commands();
    desk.send(Vec::new());
    desk.open_commands();
    desk.send(Vec::new());
    assert_eq!(cell(&desk, 0, 0), Value::Number(5.0));
    desk.press(Key::ArrowDown, Modifiers::NONE);
    desk.send(text("7"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(cell(&desk, 0, 1), Value::Number(7.0));
}

/// Окно закрывают во время показа слайдов. Вопрос о правках появится, когда
/// показ закончится.
#[test]
fn closing_during_a_slideshow_is_remembered() {
    let mut desk = deck("closing-show");
    desk.click_on("4,233333");
    desk.send(text("5"));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.press(Key::F5, Modifiers::NONE);
    assert!(!desk.sees("Слева, см"));
    assert!(!desk.close_window());
    desk.press(Key::Escape, Modifiers::NONE);
    desk.send(Vec::new());
    assert!(desk.sees("Сохранить документы?"), "{}", desk.stage.text());
}

/// Символ и просьба закрыть окно пришли в одном кадре.
#[test]
fn symbol_typed_while_the_window_closes_is_asked_about() {
    let root = folder("close-same-frame");
    let path = super::desk::file(&root, ro_documents::DocumentKind::Markdown, "a.md");
    let mut desk = Desk::new(&root.join("state"), vec![path]);
    desk.stage.is_closing = true;
    desk.stage.frame(text("я"), |ui| desk.app.show(ui));
    let commands = desk.stage.commands();
    assert!(commands.contains(&egui::ViewportCommand::CancelClose));
    desk.send(Vec::new());
    desk.send(Vec::new());
    assert!(desk.sees("Сохранить документы?"), "{}", desk.stage.text());
}
