//! Распознавание выделенной области PDF.

use super::desk::{Desk, folder};
use egui::vec2;
use ro_documents::OpenDocument;
use ro_stage::click;
use std::{fs, path::Path};

/// Первая страница F01 набрана текстом. Ответ на просьбу распознать строку
/// известен без Tesseract, поэтому он не зависит от установленных языков и
/// не ждёт распознавания.
#[test]
fn text_under_the_region_is_reported_before_recognition() {
    check_region("recognize-text-area", false);
}

#[test]
fn ocr_toolbar_dispatches_the_selected_region() {
    check_region("recognize-toolbar-area", true);
}

fn check_region(name: &str, toolbar: bool) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../fixtures/synthetic/F01.pdf");
    let root = folder(name);
    let path = root.join("F01.pdf");
    fs::copy(&source, &path).unwrap();
    let mut desk = Desk::new(&root.join("state"), vec![path.clone()]);
    // Страница растрируется в фоне, до неё на экране только узкие полосы.
    desk.wait("страница на экране", |desk| {
        let pictures = desk.stage.pictures();
        pictures
            .iter()
            .any(|(_, rect)| rect.size().min_elem() > 400.0)
    });
    let OpenDocument::Pdf(opened) = desk.document() else {
        panic!("активен не PDF");
    };
    let sheet = &opened.session.model().pages[0];
    let (width, line) = (sheet.bounds().width, sheet.text[0].rect);
    // Верхняя из крупных картинок — первая страница, остальные меньше.
    let pictures = desk.stage.pictures();
    let largest = pictures
        .iter()
        .map(|(_, rect)| rect.area())
        .fold(0.0, f32::max);
    let (_, page) = pictures
        .iter()
        .filter(|(_, rect)| rect.area() >= largest / 2.0)
        .min_by(|a, b| a.1.min.y.total_cmp(&b.1.min.y))
        .unwrap();
    let scale = page.width() / width;
    let point = page.min + vec2(line.x + line.width / 2.0, line.y + line.height / 2.0) * scale;
    desk.send([click(point.x, point.y), click(point.x, point.y)].concat());
    let OpenDocument::Pdf(opened) = desk.document() else {
        panic!("активен не PDF");
    };
    assert_eq!(opened.session.selection().region, Some(line));

    if toolbar {
        desk.click_on("OCR");
        desk.click_on("Распознать область");
    } else {
        desk.click_on("Распознать текст");
    }
    assert!(desk.sees("уже есть текст"), "{}", desk.stage.text());
    assert!(!desk.sees("Распознавание текста"), "{}", desk.stage.text());
    assert!(!desk.document().is_dirty());
    assert_eq!(fs::read(&path).unwrap(), fs::read(&source).unwrap());
}
