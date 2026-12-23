//! Поиск и замена во всех редакторах.

use ro_calc::{Cell, CellKey};
use ro_documents::{DocumentKind, OpenDocument, OpenOptions};
use ro_i18n::Language;
use ro_shell::{blank, find};

const RUSSIAN: Language = Language::Russian;

fn options() -> OpenOptions {
    let mut options = OpenOptions::default();
    options.environment.language = RUSSIAN;
    options
}

fn new(kind: DocumentKind) -> OpenDocument {
    blank(kind, &options()).unwrap().1
}

fn all(document: &mut OpenDocument, needle: &str, with: &str) -> usize {
    let places = find::find(document, needle, RUSSIAN);
    find::replace(document, &places, find::Needle::Text(needle), with, RUSSIAN).unwrap()
}

#[test]
fn replacement_is_one_undo_step() {
    let mut document = new(DocumentKind::Markdown);
    let OpenDocument::Markdown(opened) = &mut document else {
        panic!();
    };
    let edit = opened
        .session
        .model()
        .insert_text(opened.session.selection(), "Июнь, июнь и ИЮНЬ");
    opened.session.commit(edit).unwrap();
    assert_eq!(all(&mut document, "июнь", "июль"), 3);
    assert_eq!(all(&mut document, "июль", "август"), 3);
    let text = |document: &OpenDocument| match document {
        OpenDocument::Markdown(opened) => opened.session.model().text().to_owned(),
        _ => panic!(),
    };
    assert_eq!(text(&document), "август, август и август");
    document.undo();
    assert_eq!(text(&document), "июль, июль и июль");
    document.undo();
    assert_eq!(text(&document), "Июнь, июнь и ИЮНЬ");
}

#[test]
fn cells_are_found_by_value_and_changed_by_content() {
    let mut document = new(DocumentKind::Sheets);
    let OpenDocument::Sheets(opened) = &mut document else {
        panic!();
    };
    let sheet = opened.session.model().first_sheet().unwrap();
    let key = |address: &str| CellKey::new(sheet, Cell::parse(address).unwrap());
    for (address, text) in [("A1", "10"), ("A2", "=A1+5"), ("B1", "=СУММ(A1:A2)")] {
        let edit = opened.session.model().enter(key(address), text, RUSSIAN);
        opened.session.commit(edit.unwrap()).unwrap();
    }
    // «25» — только результат формулы B1: он находится, но не меняется.
    let places = find::find(&document, "25", RUSSIAN);
    assert_eq!(places, [find::Match::Cell(key("B1"))]);
    find::select(&mut document, &places[0]);
    assert_eq!(find::selected(&document, &places), Some(0));
    assert_eq!(all(&mut document, "25", "30"), 0);
    assert_eq!(all(&mut document, "СУММ", "СРЗНАЧ"), 1);
    // Ошибка в одной формуле отменяет замену целиком.
    let before = format!("{:?}", find::find(&document, "СРЗНАЧ", RUSSIAN));
    let places = find::find(&document, "a1", RUSSIAN);
    assert_eq!(places.len(), 2);
    assert!(
        find::replace(
            &mut document,
            &places,
            find::Needle::Text("a1"),
            "((",
            RUSSIAN
        )
        .is_err()
    );
    let after = format!("{:?}", find::find(&document, "СРЗНАЧ", RUSSIAN));
    assert_eq!(before, after);
}

#[test]
fn text_is_found_in_writer_and_slides() {
    let mut writer = new(DocumentKind::Writer);
    let OpenDocument::Writer(opened) = &mut writer else {
        panic!();
    };
    let edit = opened
        .session
        .model()
        .insert_text(opened.session.selection(), "Первый итог\nВторой итог");
    opened.session.commit(edit.unwrap()).unwrap();
    assert_eq!(all(&mut writer, "ИТОГ", "вывод"), 2);
    assert_eq!(find::find(&writer, "вывод", RUSSIAN).len(), 2);

    let mut slides = new(DocumentKind::Slides);
    let OpenDocument::Slides(opened) = &mut slides else {
        panic!();
    };
    let slide = opened.session.model().slides[0].id;
    let edit = opened.session.model().set_title(slide, "Итог: 5O").unwrap();
    opened.session.commit(edit).unwrap();
    assert_eq!(all(&mut slides, "5O", "50"), 1);
    let OpenDocument::Slides(opened) = &slides else {
        panic!();
    };
    assert_eq!(opened.session.model().slides[0].title(), "Итог: 50");
}
