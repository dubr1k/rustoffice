//! Нарисованная страница записывается в PDF и читается обратно.

use egui::{Align2, Color32, ColorImage, FontId, Rect, TextureOptions, pos2};
use ro_codecs::Limits;
use ro_paper::{Area, Booklet, Heading, Link, Spot, Target};
use ro_paper_view::Press;
use ro_pdf_format::{PdfFile, Standard, compose};

#[test]
fn text_pictures_links_and_outline_reach_the_file() {
    let mut press = Press::new();
    let image = ColorImage::filled([2, 2], Color32::from_rgb(200, 10, 10));
    let texture = press
        .ctx()
        .load_texture("picture", image, TextureOptions::LINEAR);
    let mut leaves = Vec::new();
    for title in ["Первая страница", "Second page"] {
        let leaf = press.leaf((300.0, 200.0), |ui| {
            let painter = ui.painter();
            let font = FontId::proportional(14.0);
            painter.text(
                pos2(20.0, 20.0),
                Align2::LEFT_TOP,
                title,
                font,
                Color32::BLACK,
            );
            let place = Rect::from_min_max(pos2(20.0, 60.0), pos2(120.0, 160.0));
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(texture.id(), place, whole, Color32::WHITE);
        });
        leaves.push(leaf.unwrap());
    }
    let area = Area {
        left: 20.0,
        top: 20.0,
        right: 120.0,
        bottom: 40.0,
    };
    let link = |target| Link { area, target };
    let spot = Spot { leaf: 1, top: 20.0 };
    leaves[0].links = vec![
        link(Target::Address("https://example.com/".to_owned())),
        link(Target::Spot(spot)),
    ];
    let heading = |level, text: &str, leaf| Heading {
        level,
        text: text.to_owned(),
        spot: Spot { leaf, top: 0.0 },
    };
    let booklet = Booklet {
        title: Some("Отчёт".to_owned()),
        author: None,
        language: Some("ru".to_owned()),
        leaves,
        // Пропущенный уровень не мешает.
        outline: vec![heading(0, "Глава", 0), heading(2, "Раздел", 1)],
    };
    let bytes = compose(&booklet, Standard::Ordinary).unwrap();
    let (_, document) = PdfFile::open(bytes, Limits::default()).unwrap();
    assert_eq!(document.pages.len(), 2);
    assert_eq!(document.pages[0].plain_text().trim(), "Первая страница");
    assert_eq!(document.pages[1].plain_text().trim(), "Second page");
    assert_eq!(document.pages[0].images.len(), 1);
    assert_eq!(document.pages[0].links.len(), 2);
}

#[test]
fn text_outside_the_page_does_not_stop_the_export() {
    let mut press = Press::new();
    let leaf = press.leaf((300.0, 200.0), |ui| {
        let line = |at, text| {
            let font = FontId::proportional(14.0);
            ui.painter()
                .text(at, Align2::LEFT_TOP, text, font, Color32::BLACK);
        };
        line(pos2(20.0, 20.0), "Рядом");
        line(pos2(5000.0, 20.0), "Далеко");
    });
    let mut leaf = leaf.unwrap();
    let export = |leaf: &ro_paper::Leaf| {
        let booklet = Booklet {
            leaves: vec![leaf.clone()],
            ..Booklet::default()
        };
        let bytes = compose(&booklet, Standard::Ordinary).unwrap();
        let (_, document) = PdfFile::open(bytes, Limits::default()).unwrap();
        document.pages[0].plain_text().trim().to_owned()
    };
    assert_eq!(export(&leaf), "Рядом");
    // Вся страница состоит из строки за её краем.
    for item in &mut leaf.items {
        *item = item.moved(1000.0, 0.0);
        item.clip = None;
    }
    assert_eq!(export(&leaf), "");
}

#[test]
fn a_booklet_without_pages_is_refused() {
    assert!(compose(&Booklet::default(), Standard::Ordinary).is_err());
}
