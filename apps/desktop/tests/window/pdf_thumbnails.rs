//! Отдельно проверяем экранные отметки и сохраняемую правку страниц.
use super::desk::{COMMAND, Desk, folder, options};
use super::fields::{copy, open};
use egui::Key;
use ro_documents::OpenDocument;
use ro_pdf::PdfSession;

fn session(desk: &Desk) -> &PdfSession {
    let OpenDocument::Pdf(opened) = desk.document() else {
        panic!("не открыт PDF");
    };
    &opened.session
}

#[test]
fn comparing_two_pages_moves_only_the_reference_and_preserves_the_editor() {
    let root = folder("pdf-split-view");
    let mut desk = open(&root, vec![copy(&root, "compare.pdf")]);
    desk.click_on("100 %");
    desk.click_on("Разделить окно");
    desk.choose("Следующая страница для сверки");
    assert!(desk.sees("2 / 4"));
    assert_eq!(session(&desk).selection().page, 0);
    desk.choose("Кратко");
    desk.click_on("Страница 3");
    desk.wait("редактор перешёл на лист 3", |d| {
        d.sees("Страница 3 из 4")
    });
    assert!(desk.sees("2 / 4"));
    desk.choose("Показать текущую страницу для сверки");
    assert!(desk.sees("3 / 4"));
    desk.click_on("100 %");
    desk.click_on("Разделить окно");
    assert!(!desk.sees("3 / 4"));
    assert_eq!(session(&desk).selection().page, 2);
    desk.click_on("100 %");
    desk.click_on("По высоте страницы");
    desk.choose("Предыдущий вид");
    assert!(desk.sees("100 %"));
    assert!(!desk.document().is_dirty());
}

#[test]
fn marked_pages_can_be_rotated_or_deleted_without_the_page_between() {
    let root = folder("pdf-marked-pages");
    let mut desk = open(&root, vec![copy(&root, "marked.pdf")]);
    desk.choose("Кратко");
    let mark = |desk: &mut Desk| {
        let point = desk.stage.find("Страница 3").unwrap().center();
        desk.send(ro_stage::click_with(point.x, point.y, COMMAND));
        assert!(desk.sees("Отмечено: 2"), "{}", desk.stage.text());
    };
    mark(&mut desk);
    desk.choose("Повернуть отмеченные страницы");
    let pages = &session(&desk).model().pages;
    assert_eq!(
        pages.iter().map(|p| p.turns).collect::<Vec<_>>(),
        [1, 0, 1, 0]
    );
    desk.press(Key::Z, COMMAND);
    assert!(!desk.document().is_dirty());
    mark(&mut desk);
    desk.click_on("Удалить отмеченные");
    let pages = &session(&desk).model().pages;
    assert_eq!(pages.len(), 2);
    assert_eq!(pages[0].source, ro_pdf::PageSource::File(1));
    assert_eq!(pages[1].source, ro_pdf::PageSource::File(3));
    desk.press(Key::Z, COMMAND);
    assert_eq!(session(&desk).model().pages.len(), 4);
    assert!(!desk.document().is_dirty());
}

#[test]
fn grid_marks_disjoint_pages_and_duplicates_only_them() {
    let root = folder("pdf-grid-duplicate");
    let mut desk = open(&root, vec![copy(&root, "grid.pdf")]);
    let height = |d: &Desk| d.stage.find("Страница 1").unwrap().center().y;
    let old = height(&desk);
    desk.choose("Уменьшить миниатюры");
    assert!(height(&desk) < old);
    desk.choose("Увеличить миниатюры");
    assert_eq!(height(&desk), old);
    desk.choose("Сетка миниатюр");
    let point = |name| desk.stage.find(name).unwrap().center();
    assert_eq!(point("1").y, point("2").y);
    let third = point("3");
    desk.send(ro_stage::click_with(third.x, third.y, COMMAND));
    assert!(desk.sees("Отмечено: 2"), "{}", desk.stage.text());
    assert!(!desk.document().is_dirty());
    desk.choose("Дублировать страницы");
    assert_eq!(session(&desk).model().pages.len(), 6);
    assert_eq!(session(&desk).selection().pages(), 3..5);
    let bytes = desk.document().write().unwrap();
    let OpenDocument::Pdf(reopened) = OpenDocument::open(bytes, &options()).unwrap() else {
        panic!("не открыт PDF");
    };
    let pages = &reopened.session.model().pages;
    assert_eq!(pages.len(), 6);
    assert_eq!(pages[0].plain_text(), pages[3].plain_text());
    assert_eq!(pages[2].images, pages[4].images);
    assert!(!pages[4].images.is_empty());
    desk.press(Key::Z, COMMAND);
    assert_eq!(session(&desk).model().pages.len(), 4);
    assert!(!desk.document().is_dirty());
}
