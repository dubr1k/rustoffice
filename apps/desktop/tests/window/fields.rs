//! Текст в поле панели или ячейке ещё не записан в документ. Сохранение,
//! закрытие, смена вкладки и щелчок по странице сначала записывают его туда,
//! где его набирали.

use super::desk::{COMMAND, Desk, folder};
use egui::accesskit::Role;
use egui::{Key, Modifiers, vec2};
use ro_calc::Value;
use ro_documents::OpenDocument;
use ro_stage::{click, text};
use std::path::{Path, PathBuf};
use std::{fs, thread, time::Duration};

pub(super) const NOTE: &str = "Количество сверено";

pub(super) fn copy(root: &Path, name: &str) -> PathBuf {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic/F01.pdf");
    let path = root.join(name);
    fs::copy(source, &path).unwrap();
    path
}

pub(super) fn open(root: &Path, files: Vec<PathBuf>) -> Desk {
    let mut desk = Desk::new(&root.join("state"), files);
    desk.stage.ctx.enable_accesskit();
    desk.wait("страница на экране", |desk| {
        let pictures = desk.stage.pictures();
        pictures
            .iter()
            .any(|(_, rect)| rect.size().min_elem() > 400.0)
    });
    desk
}

/// Щёлкает по элементу с названием из дерева доступности.
pub(super) fn click_named(desk: &mut Desk, role: Role, label: &str) {
    let (x, y) = place(desk, role, label);
    desk.send(click(x, y));
}

/// Середина элемента с названием из дерева доступности.
pub(super) fn place(desk: &Desk, role: Role, label: &str) -> (f32, f32) {
    let tree = desk.stage.accessibility().expect("нет дерева AccessKit");
    let mut nodes = tree.nodes.iter().map(|(_, node)| node);
    let node = nodes.find(|n| n.role() == role && n.label().is_some_and(|l| l.starts_with(label)));
    let place = node.and_then(|node| node.bounds());
    let place = place.unwrap_or_else(|| panic!("нет элемента «{label}»"));
    let (x, y) = ((place.x0 + place.x1) / 2.0, (place.y0 + place.y1) / 2.0);
    (x as f32, y as f32)
}

/// Точка первой страницы в середине строки текста с этим номером.
fn line(desk: &Desk, number: usize) -> egui::Pos2 {
    let OpenDocument::Pdf(opened) = desk.document() else {
        panic!("активен не PDF");
    };
    let sheet = &opened.session.model().pages[0];
    let (width, line) = (sheet.bounds().width, sheet.text[number].rect);
    let pictures = desk.stage.pictures();
    let pages = pictures.iter().map(|(_, rect)| rect);
    let page = pages
        .filter(|rect| rect.size().min_elem() > 400.0)
        .min_by(|a, b| a.min.y.total_cmp(&b.min.y))
        .unwrap();
    let scale = page.width() / width;
    page.min + vec2(line.x + line.width / 2.0, line.y + line.height / 2.0) * scale
}

/// Выделяет строку и отмечает её цветом. Пометка остаётся выбранной.
pub(super) fn mark(desk: &mut Desk, number: usize) {
    // Щелчок по кнопке перед этим не должен сойти за первый из трёх.
    desk.send(Vec::new());
    desk.send(Vec::new());
    let point = line(desk, number);
    desk.send([click(point.x, point.y), click(point.x, point.y)].concat());
    desk.click_on("Выделить");
}

/// Набирает текст пометки и оставляет поле в фокусе.
pub(super) fn write_note(desk: &mut Desk) {
    click_named(desk, Role::MultilineTextInput, "Текст пометки");
    desk.send(text(NOTE));
}

pub(super) fn notes(desk: &Desk, tab: usize) -> Vec<String> {
    let OpenDocument::Pdf(opened) = &desk.app.window().tabs()[tab].document else {
        panic!("не PDF");
    };
    let marks = opened.session.model().pages[0].annotations.iter();
    marks.map(|mark| mark.contents.clone()).collect()
}

/// Файл на диске, прочитанный заново.
fn saved_notes(path: &Path) -> Vec<String> {
    let bytes = fs::read(path).unwrap();
    let document = OpenDocument::open(bytes, &super::desk::options()).unwrap();
    let OpenDocument::Pdf(opened) = document else {
        panic!("не PDF");
    };
    let marks = opened.session.model().pages[0].annotations.iter();
    marks.map(|mark| mark.contents.clone()).collect()
}

pub(super) fn saved(desk: &mut Desk, path: &Path, before: &[u8]) {
    desk.wait("запись файла", |_| {
        fs::read(path).unwrap() != before
    });
    desk.wait("вкладка сохранена", |desk| {
        !desk.document().is_dirty()
    });
}

#[test]
fn save_button_writes_the_note_being_typed() {
    let root = folder("note-save-button");
    let path = copy(&root, "a.pdf");
    let mut desk = open(&root, vec![path.clone()]);
    let before = fs::read(&path).unwrap();
    mark(&mut desk, 1);
    write_note(&mut desk);
    click_named(&mut desk, Role::Button, "Сохранить");
    saved(&mut desk, &path, &before);
    assert_eq!(saved_notes(&path), [NOTE]);
}

#[test]
fn save_keys_write_the_note_and_leave_the_field_active() {
    let root = folder("note-save-keys");
    let path = copy(&root, "a.pdf");
    let mut desk = open(&root, vec![path.clone()]);
    let before = fs::read(&path).unwrap();
    mark(&mut desk, 1);
    write_note(&mut desk);
    desk.press(Key::S, COMMAND);
    saved(&mut desk, &path, &before);
    assert_eq!(saved_notes(&path), [NOTE]);
    // Набор продолжается в поле, а не на странице, где Backspace удалил бы
    // пометку целиком.
    desk.send(text("!"));
    desk.press(Key::Backspace, Modifiers::NONE);
    desk.send(text("."));
    desk.press(Key::S, COMMAND);
    desk.wait("вторая запись", |_| {
        saved_notes(&path) == [format!("{NOTE}.")]
    });
    // Сообщение о записи исчезает через несколько секунд. Ввод не прерывается.
    desk.wait("сообщение исчезло", |desk| {
        !desk.sees("сохранён.")
    });
    desk.send(text(" Да"));
    assert_eq!(notes(&desk, 0), [format!("{NOTE}. Да")]);
}

#[test]
fn closing_the_window_asks_about_the_text_in_a_field() {
    let root = folder("field-note-closing");
    let path = copy(&root, "a.pdf");
    let mut desk = open(&root, vec![path.clone()]);
    let before = fs::read(&path).unwrap();
    mark(&mut desk, 1);
    desk.press(Key::S, COMMAND);
    saved(&mut desk, &path, &before);
    write_note(&mut desk);
    // Сам текст пометки — единственная правка.
    assert!(!desk.close_window());
    assert!(desk.sees("Сохранить документы?"), "{}", desk.stage.text());
    assert_eq!(notes(&desk, 0), [NOTE]);
}

#[test]
fn note_stays_with_its_mark_after_a_click_elsewhere() {
    let root = folder("note-other-mark");
    let mut desk = open(&root, vec![copy(&root, "a.pdf")]);
    mark(&mut desk, 1);
    mark(&mut desk, 3);
    write_note(&mut desk);
    // Щелчок по первой пометке выбирает её в том же кадре.
    let point = line(&desk, 1);
    desk.send(click(point.x, point.y));
    assert_eq!(notes(&desk, 0), ["", NOTE]);
}

#[test]
fn note_stays_in_its_document_after_a_tab_change() {
    let root = folder("note-other-tab");
    let files = vec![copy(&root, "a.pdf"), copy(&root, "b.pdf")];
    let mut desk = open(&root, files);
    mark(&mut desk, 1);
    desk.click_on("a.pdf");
    thread::sleep(Duration::from_millis(50));
    desk.wait("страница первой вкладки", |desk| {
        let pictures = desk.stage.pictures();
        pictures
            .iter()
            .any(|(_, rect)| rect.size().min_elem() > 400.0)
    });
    mark(&mut desk, 1);
    write_note(&mut desk);
    desk.click_on("b.pdf");
    assert_eq!(
        (notes(&desk, 0), notes(&desk, 1)),
        (vec![NOTE.to_owned()], vec![String::new()])
    );
}

#[test]
fn save_keys_write_the_cell_being_edited() {
    let root = folder("cell-save-keys");
    let source = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../fixtures/synthetic/monthly-report/ru/book.xlsx");
    let path = root.join("book.xlsx");
    fs::copy(source, &path).unwrap();
    let before = fs::read(&path).unwrap();
    let mut desk = Desk::new(&root.join("state"), vec![path.clone()]);
    let value = |document: &OpenDocument| {
        let OpenDocument::Sheets(opened) = document else {
            panic!("не Sheets");
        };
        let book = &opened.session.model().book;
        let sheet = book.sheets()[0].id;
        book.value(ro_calc::CellKey::new(sheet, ro_calc::Cell::new(1, 0)))
    };
    desk.press(Key::ArrowDown, Modifiers::NONE);
    desk.send(text("4"));
    desk.press(Key::S, COMMAND);
    saved(&mut desk, &path, &before);
    let bytes = fs::read(&path).unwrap();
    let copy = OpenDocument::open(bytes, &super::desk::options()).unwrap();
    assert_eq!(value(&copy), Value::Number(4.0));
    // Клавиатура вернулась сетке.
    desk.press(Key::ArrowUp, Modifiers::NONE);
    desk.press(Key::ArrowDown, Modifiers::NONE);
    desk.send(text("5"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert_eq!(value(desk.document()), Value::Number(5.0));
}

/// Формула с ошибкой не входит в книгу. Окно и вкладка ждут, пока её исправят
/// или отменят, иначе набранное пропало бы без следа.
#[test]
fn closing_waits_for_a_broken_formula() {
    let root = folder("cell-broken");
    let mut desk = Desk::new(&root, Vec::new());
    desk.click_on("Таблица");
    desk.send(text("=СУММ(1;;*"));
    assert!(!desk.close_window());
    desk.press(Key::W, COMMAND);
    assert_eq!(desk.app.window().tabs().len(), 1);
    assert!(desk.sees("=СУММ(1;;*"), "{}", desk.stage.text());
    desk.press(Key::Escape, Modifiers::NONE);
    desk.press(Key::W, COMMAND);
    assert!(desk.app.window().tabs().is_empty());
}

#[test]
fn typed_note_is_undone_in_one_step() {
    let root = folder("note-undo");
    let mut desk = open(&root, vec![copy(&root, "a.pdf")]);
    mark(&mut desk, 1);
    write_note(&mut desk);
    desk.send(text(" дважды"));
    assert_eq!(notes(&desk, 0), [format!("{NOTE} дважды")]);
    click_named(&mut desk, Role::Button, "Отменить");
    assert_eq!(notes(&desk, 0), [""]);
    click_named(&mut desk, Role::Button, "Повторить");
    assert_eq!(notes(&desk, 0), [format!("{NOTE} дважды")]);
}

#[test]
fn pdf_two_columns_need_explicit_preview_and_undo_together() {
    let root = folder("pdf-columns");
    let path = root.join("columns.pdf");
    let source = include_bytes!("../../../../crates/formats/pdf/tests/samples/columns.pdf");
    fs::write(&path, source).unwrap();
    let mut desk = open(&root, vec![path]);
    desk.open_commands();
    desk.send(text("Править текст и изображения страницы"));
    desk.press(Key::Enter, Modifiers::NONE);
    let at = line(&desk, 1);
    desk.tap(at.x, at.y);
    desk.click_on("Править абзац…");
    desk.click_on("Включить правую колонку");
    assert!(desk.sees("Только левая колонка"));
    click_named(&mut desk, Role::MultilineTextInput, "Текст абзаца");
    desk.press(Key::A, COMMAND);
    desk.send(vec![egui::Event::Paste(
        "One\nTwo\nThree\nFour\nFive".into(),
    )]);
    assert!(!desk.document().is_dirty());
    desk.click_on("Применить абзац");
    let OpenDocument::Pdf(opened) = desk.document() else {
        unreachable!()
    };
    let page = &opened.session.model().pages[0];
    assert_eq!(page.text[0].text, "FIELD NOTES");
    assert_eq!(page.text[1].text, "One");
    assert_eq!(page.text[2].text, "Five");
    desk.press(Key::Z, COMMAND);
    assert!(!desk.document().is_dirty());
}

#[test]
fn pdf_paragraph_previews_before_apply_and_undo_restores_all_lines() {
    let root = folder("pdf-paragraph");
    let path = copy(&root, "paragraph.pdf");
    let mut desk = open(&root, vec![path]);
    desk.open_commands();
    desk.send(text("Править текст и изображения страницы"));
    desk.press(Key::Enter, Modifiers::NONE);
    let at = line(&desk, 2);
    desk.tap(at.x, at.y);
    desk.click_on("Править абзац…");
    click_named(&mut desk, Role::MultilineTextInput, "Текст абзаца");
    desk.press(Key::A, COMMAND);
    desk.send(text("verylongwordthatwillnotfit"));
    assert!(desk.sees("текст не помещается"), "{}", desk.stage.text());
    assert!(!desk.document().is_dirty());
    desk.press(Key::A, COMMAND);
    desk.send(vec![egui::Event::Paste("Price: 4\nTotal: 8".into())]);
    assert!(!desk.document().is_dirty());
    desk.click_on("Применить абзац");
    let content = |desk: &Desk| {
        let OpenDocument::Pdf(opened) = desk.document() else {
            unreachable!()
        };
        opened.session.model().pages[0].plain_text()
    };
    let edited = content(&desk);
    assert!(
        edited.contains("Price: 4") && edited.contains("Total: 8"),
        "{edited}"
    );
    assert!(!edited.contains("Quantity: 4"));
    desk.press(Key::Z, COMMAND);
    let restored = content(&desk);
    assert!(restored.contains("Quantity: 4") && restored.contains("Total: 50"));
    assert!(!desk.document().is_dirty());
}
