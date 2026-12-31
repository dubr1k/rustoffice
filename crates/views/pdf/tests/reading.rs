//! Просмотр, выделение и пометки в окне без экрана.

#[path = "reading/blank.rs"]
mod blank;
#[path = "reading/eraser.rs"]
mod eraser;
#[path = "reading/images.rs"]
mod images;
#[path = "reading/measure.rs"]
mod measure;
#[path = "reading/shapes.rs"]
mod shapes;

use std::fmt::Write;
use std::sync::Arc;
use std::time::{Duration, Instant};

use egui::{Event, Key, Modifiers};
use ro_codecs::Limits;
use ro_i18n::Language;
use ro_pdf::{AnnotationKind, OcrLayer, OcrWord, PdfSession, Rect, Selection};
use ro_pdf_format::PdfFile;
use ro_pdf_view::{PdfSource, PdfView, Review};
use ro_stage::{Stage, click, drag, key, press, release};
use ro_view_kit::Kit;

/// Три страницы 300×400. На первой текст и пометка с собственным рисунком.
fn sample() -> Vec<u8> {
    let text = "BT /F1 20 Tf 40 340 Td (Hello page) Tj ET";
    let stream = |entries: &str, body: &str| {
        let length = body.len();
        format!("<<{entries}/Length {length}>>\nstream\n{body}\nendstream")
    };
    let page = "/Type/Page/Parent 2 0 R/MediaBox[0 0 300 400]/Resources<</Font<</F1 7 0 R>>>>";
    let look = stream(
        "/Type/XObject/Subtype/Form/BBox[100 100 150 120]",
        "1 0 0 rg 100 100 50 20 re f",
    );
    let objects = [
        "<</Type/Catalog/Pages 2 0 R>>".to_owned(),
        "<</Type/Pages/Count 3/Kids[3 0 R 4 0 R 5 0 R]>>".to_owned(),
        format!("<<{page}/Contents 6 0 R/Annots[8 0 R]>>"),
        format!("<<{page}>>"),
        format!("<<{page}>>"),
        stream("", text),
        "<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>".to_owned(),
        "<</Type/Annot/Subtype/Square/Rect[100 100 150 120]/Contents(old)/AP<</N 9 0 R>>>>"
            .to_owned(),
        look,
    ];
    let mut output = String::from("%PDF-1.5\n");
    let mut table = String::from("xref\n0 10\n0000000000 65535 f \n");
    for (index, body) in objects.iter().enumerate() {
        writeln!(table, "{:010} 00000 n ", output.len()).unwrap();
        write!(output, "{} 0 obj\n{body}\nendobj\n", index + 1).unwrap();
    }
    let start = output.len();
    let trailer = "trailer\n<</Size 10/Root 1 0 R>>\nstartxref";
    write!(output, "{table}{trailer}\n{start}\n%%EOF").unwrap();
    output.into_bytes()
}

struct Desk {
    stage: Stage,
    kit: Kit,
    view: PdfView,
    session: PdfSession,
    source: PdfSource,
}

impl Desk {
    fn new() -> Self {
        Self::with_size(800., 600.)
    }

    fn with_size(width: f32, height: f32) -> Self {
        let (file, document) = PdfFile::open(sample(), Limits::default()).unwrap();
        let file = Arc::new(file);
        let source = PdfSource {
            bytes: Arc::clone(file.bytes()),
            marked: Arc::new(move |document, import| file.marked(document, import).ok().flatten()),
        };
        let mut desk = Self {
            stage: Stage::new(width, height),
            kit: Kit::new(Language::Russian),
            view: PdfView::default(),
            session: PdfSession::new(document),
            source,
        };
        desk.send(Vec::new());
        desk
    }

    fn send(&mut self, events: Vec<Event>) {
        for events in [events, Vec::new()] {
            let (view, session) = (&mut self.view, &mut self.session);
            self.stage.frame(events, |ui| {
                view.show(ui, &self.kit, session, 1.0, &self.source);
            });
        }
    }

    /// Точка страницы в пунктах. Первая страница начинается в (200, 14).
    fn at(x: f32, y: f32) -> (f32, f32) {
        (200.0 + x * 4.0 / 3.0, 14.0 + y * 4.0 / 3.0)
    }

    fn pull(&mut self, from: (f32, f32), to: (f32, f32)) {
        let (from, to) = (Self::at(from.0, from.1), Self::at(to.0, to.1));
        self.send(press(from.0, from.1));
        self.send(drag((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0));
        self.send(drag(to.0, to.1));
        self.send(release(to.0, to.1));
    }

    fn wait(&mut self, page: usize) {
        let started = Instant::now();
        while !self.view.is_drawn(self.session.model(), page) {
            assert!(started.elapsed() < Duration::from_secs(20), "нет страницы");
            std::thread::sleep(Duration::from_millis(5));
            self.send(Vec::new());
        }
    }
}

#[test]
fn fractional_zoom_returns_to_a_pixel_aligned_page() {
    let mut desk = Desk::new();
    let manager = desk.stage.ctx.tex_manager();
    for zoom in [1., 1.375, 2., 0.875, 0.67, 1.] {
        let expected = (egui::vec2(300., 400.) * (zoom * ro_view_kit::SCREEN_PER_POINT)).round();
        let start = Instant::now();
        loop {
            desk.stage.frame(Vec::new(), |ui| {
                desk.view
                    .show(ui, &desk.kit, &mut desk.session, zoom, &desk.source);
            });
            let pictures = desk.stage.pictures();
            if let Some((id, rect)) = pictures.first()
                && let Some(meta) = manager.read().meta(*id)
                && meta.resolution == [expected.x as usize, expected.y as usize]
            {
                assert_eq!(rect.size(), expected, "zoom {zoom}");
                assert_eq!(rect.min.to_vec2(), rect.min.to_vec2().round());
                break;
            }
            assert!(
                start.elapsed() < Duration::from_secs(10),
                "{zoom} {pictures:?}"
            );
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

#[test]
fn zooming_out_discards_the_high_resolution_crop() {
    let mut desk = Desk::new();
    desk.stage.ctx.set_pixels_per_point(2.);
    let pages = |stage: &Stage| {
        stage
            .pictures()
            .into_iter()
            .filter(|(id, _)| *id != egui::TextureId::default())
            .map(|(_, rect)| rect)
            .collect::<Vec<_>>()
    };
    let start = Instant::now();
    loop {
        desk.stage.frame(Vec::new(), |ui| {
            desk.view
                .show(ui, &desk.kit, &mut desk.session, 4., &desk.source);
        });
        // Видна только первая страница. Вторая текстура — подробный фрагмент.
        if pages(&desk.stage).len() == 2 {
            break;
        }
        assert!(
            start.elapsed() < Duration::from_secs(10),
            "{:?}",
            pages(&desk.stage)
        );
        std::thread::sleep(Duration::from_millis(5));
    }
    desk.send(Vec::new());
    // В окне может быть видно и начало второй страницы.
    let visible = pages(&desk.stage);
    assert!(!visible.is_empty());
    assert!(
        visible.iter().all(|rect| rect.width() == 400.0),
        "{visible:?}"
    );
}

#[test]
fn resuming_shows_the_start_of_a_large_sheet_and_centers_a_small_one() {
    for zoom in [2., 0.5] {
        // При повторном открытии нет прокрутки, начатой в прежнем окне.
        let mut desk = Desk::new();
        desk.view = PdfView::default();
        desk.stage = Stage::new(800., 600.);
        desk.session.select(Selection {
            page: 1,
            ..Default::default()
        });
        desk.view.resume_at(1);
        for _ in 0..4 {
            desk.stage.frame(Vec::new(), |ui| {
                desk.view
                    .show(ui, &desk.kit, &mut desk.session, zoom, &desk.source);
            });
        }
        assert_eq!(desk.view.current_page(), 2);
        let start = Instant::now();
        while !desk.view.is_drawn(desk.session.model(), 1) {
            assert!(start.elapsed() < Duration::from_secs(20));
            std::thread::sleep(Duration::from_millis(5));
            desk.stage.frame(Vec::new(), |ui| {
                desk.view
                    .show(ui, &desk.kit, &mut desk.session, zoom, &desk.source);
            });
        }
        let scale = zoom * ro_view_kit::SCREEN_PER_POINT;
        let x = (400. - 150. * scale).max(14.);
        let y = (300. - 200. * scale).max(14.);
        let pages = desk.stage.pictures();
        assert!(
            pages
                .iter()
                .any(|(_, rect)| (rect.min - egui::pos2(x, y)).length() < 1.
                    && (rect.width() - 300. * scale).abs() < 1.),
            "{zoom}: {pages:?}"
        );
    }
}

#[test]
fn zoom_at_cursor_and_lens_keep_the_underlying_pdf_point() {
    let mut desk = Desk::new();
    desk.wait(0);
    let pointer = egui::pos2(350., 150.);
    let at = egui::vec2(112.5, 102.);
    desk.view.manual_zoom(Some(pointer));
    desk.view.magnifier = true;
    for _ in 0..3 {
        desk.stage.frame(vec![Event::PointerMoved(pointer)], |ui| {
            desk.view
                .show(ui, &desk.kit, &mut desk.session, 3., &desk.source);
        });
    }
    for scale in [4., 10.] {
        let pages = desk.stage.pictures();
        assert!(
            pages
                .iter()
                .any(|(_, rect)| (rect.width() - 300. * scale).abs() < 1.
                    && (rect.min + at * scale - pointer).length() < 1.),
            "{scale}: {pages:?}"
        );
    }
    assert_eq!(desk.session.undo_depth(), 0);
}

#[test]
fn scrolling_up_in_width_mode_does_not_jump_to_top_of_previous_sheet() {
    let mut desk = Desk::new();
    desk.view.set_fit_mode(Some(ro_pdf_view::FitMode::Width));
    desk.session.select(Selection {
        page: 1,
        ..Default::default()
    });
    desk.send(vec![]);
    let wheel = egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: egui::vec2(0., 20.),
        phase: egui::TouchPhase::Move,
        source: egui::MouseWheelSource::Trackpad,
        modifiers: Modifiers::NONE,
    };
    for _ in 0..20 {
        desk.send(vec![
            Event::PointerMoved(egui::pos2(220., 240.)),
            wheel.clone(),
        ]);
    }
    desk.wait(0);
    desk.send(vec![]);
    assert_eq!(desk.view.current_page(), 1);
    let pages = desk.stage.pictures();
    assert!(
        pages
            .iter()
            .any(|(_, rect)| rect.top() < -400. && rect.bottom() > 300.),
        "{pages:?}"
    );
}

#[test]
fn width_height_content_and_region_fit_the_editable_canvas() {
    use ro_pdf_view::FitMode;
    let mut desk = Desk::new();
    desk.wait(0);
    let scale = |desk: &Desk| desk.view.fitted_zoom().unwrap() * ro_view_kit::SCREEN_PER_POINT;
    desk.view.set_fit_mode(Some(FitMode::Width));
    desk.send(Vec::new());
    assert!((scale(&desk) * 300. - 772.).abs() < 0.1);
    desk.view.set_fit_mode(Some(FitMode::Height));
    desk.send(Vec::new());
    assert!((scale(&desk) * 400. - 572.).abs() < 0.1);
    desk.view.set_fit_mode(Some(FitMode::Content));
    desk.send(Vec::new());
    // В содержимое входят заголовок и квадрат у нижнего края.
    assert!(
        scale(&desk) > 572. / 400. && scale(&desk) < 572. / 240.,
        "{}",
        scale(&desk)
    );
    desk.session.select(Selection {
        region: Some(Rect::new(95., 155., 110., 90.)),
        ..Default::default()
    });
    desk.view.set_fit_mode(Some(FitMode::Region));
    desk.send(Vec::new());
    assert!((scale(&desk) * 90. - 572.).abs() < 0.1);
    assert_eq!(desk.view.previous_view(), Some(1.));
    desk.send(Vec::new());
    assert_eq!(desk.view.fit_mode(), Some(FitMode::Content));
    assert_eq!(
        desk.session.selection().region,
        Some(Rect::new(95., 155., 110., 90.))
    );
}

#[test]
fn blank_double_click_and_text_double_click_do_not_compete() {
    let mut desk = Desk::new();
    let (x, y) = Desk::at(210., 245.);
    desk.send(click(x, y));
    desk.send(click(x, y));
    assert_eq!(desk.view.fit_mode(), Some(ro_pdf_view::FitMode::Page));
    let mut text = Desk::new();
    let rect = text.session.model().pages[0].text[0].rect;
    let (x, y) = Desk::at(rect.x + rect.width * 0.5, rect.y + rect.height * 0.5);
    text.send(click(x, y));
    text.send(click(x, y));
    assert_eq!(text.view.fit_mode(), None);
    assert_eq!(text.session.selection().region, Some(rect));
}

#[test]
fn fitted_landscape_page_maps_drags_to_pdf_points() {
    // Второй лист после поворота — 400×300. С полями по 14 экранных точек
    // помещаются 80×60 по ширине или 600×450 по высоте.
    for (width, height, scale) in [(108., 400., 0.2), (800., 478., 1.5)] {
        let mut desk = Desk::with_size(width, height);
        desk.view.toggle_fit_page();
        desk.send(Vec::new());
        let turn = desk.session.model().turn_pages(1..2, 1).unwrap();
        desk.session.commit(turn).unwrap();
        desk.send(Vec::new());
        assert_eq!(desk.view.current_page(), 2);
        let zoom = desk.view.fitted_zoom().unwrap();
        assert!((zoom * ro_view_kit::SCREEN_PER_POINT - scale).abs() < 0.001);

        let (x, y) = (width / 2., height / 2.);
        let (dx, dy) = (100. * scale, 90. * scale);
        desk.send(press(x - dx, y - dy));
        desk.send(drag(x + dx, y + dy));
        desk.send(release(x + dx, y + dy));
        let selection = desk.session.selection();
        assert_eq!(selection.page, 1);
        let rect = selection.region.expect("область на повёрнутой странице");
        assert!(
            (rect.x - 100.).abs() < 0.1 && (rect.y - 60.).abs() < 0.1,
            "{rect:?}"
        );
        assert!(
            (rect.width - 200.).abs() < 0.1 && (rect.height - 180.).abs() < 0.1,
            "{rect:?}"
        );
    }
}

#[test]
fn drag_is_cancelled_when_its_page_is_removed() {
    let mut desk = Desk::new();
    desk.view.toggle_fit_page();
    desk.session.select(Selection {
        page: 2,
        ..Selection::default()
    });
    desk.send(Vec::new());
    assert_eq!(desk.view.current_page(), 3);
    desk.send(press(370., 270.));
    desk.send(drag(400., 300.));
    let remove = desk.session.model().remove_pages(2..3).unwrap();
    desk.session.commit(remove).unwrap();
    desk.send(release(430., 330.));
    assert!(desk.session.selection().region.is_none());
    assert_eq!(desk.view.current_page(), 2);
}

#[test]
fn fitted_page_follows_keyboard_and_keeps_the_current_sheet_on_exit() {
    let mut desk = Desk::new();
    desk.view.toggle_fit_page();
    desk.send(click(400., 300.));
    for (key_code, page) in [(Key::PageDown, 2), (Key::Space, 3), (Key::PageUp, 2)] {
        desk.send(key(key_code, Modifiers::NONE));
        (0..10).for_each(|_| desk.send(Vec::new()));
        assert_eq!(desk.view.current_page(), page);
        assert_eq!(desk.session.selection().page + 1, page);
    }
    desk.view.toggle_fit_page();
    desk.send(Vec::new());
    assert_eq!(desk.view.fitted_zoom(), None);
    assert_eq!(desk.view.current_page(), 2);
}

#[test]
fn pages_are_drawn_and_followed() {
    let mut desk = Desk::new();
    desk.wait(0);
    assert_eq!(desk.view.current_page(), 1);
    let (x, y) = Desk::at(20.0, 300.0);
    desk.send(click(x, y));
    desk.send(key(Key::End, Modifiers::NONE));
    (0..10).for_each(|_| desk.send(Vec::new()));
    assert_eq!(desk.session.selection().page, 2);
    desk.wait(2);
    desk.send(key(Key::PageUp, Modifiers::NONE));
    (0..10).for_each(|_| desk.send(Vec::new()));
    assert_eq!(desk.view.current_page(), 2);
    assert_eq!(desk.session.selection().page, 1);
}

#[test]
fn region_is_selected_and_marked() {
    let mut desk = Desk::new();
    desk.pull((30.0, 30.0), (180.0, 70.0));
    let region = desk.session.selection().region.unwrap();
    assert!((region.x - 30.0).abs() < 0.6 && (region.width - 150.0).abs() < 1.0);
    let edit = desk
        .session
        .model()
        .annotate(0, AnnotationKind::Highlight, region, "важно", "RustOffice")
        .unwrap();
    desk.session.commit(edit).unwrap();
    let id = desk.session.selection().annotation;
    desk.send(key(Key::Escape, Modifiers::NONE));
    assert_eq!(*desk.session.selection(), Selection::default());
    let (x, y) = Desk::at(100.0, 50.0);
    desk.send(click(x, y));
    assert_eq!(desk.session.selection().annotation, id);
    // Область не выходит за страницу.
    desk.pull((250.0, 350.0), (500.0, 390.0));
    let region = desk.session.selection().region.unwrap();
    assert!((region.right() - 300.0).abs() < 0.1);
}

/// Текстура изображения, нарисованного в этой области страницы.
/// В долгий кадр нажатие и движение приходят вместе. Область начинается там,
/// где нажали.
#[test]
fn region_starts_where_the_button_was_pressed() {
    let mut desk = Desk::new();
    let ((x, y), (right, bottom)) = (Desk::at(50.0, 60.0), Desk::at(150.0, 100.0));
    desk.send([press(x, y), drag(x + 40.0, y + 15.0)].concat());
    desk.send(drag(right, bottom));
    desk.send(release(right, bottom));
    let region = desk.session.selection().region.unwrap();
    assert!((region.x - 50.0).abs() < 1.0, "{region:?}");
    assert!((region.y - 60.0).abs() < 1.0, "{region:?}");
}

fn painted(desk: &Desk, area: Rect) -> Option<egui::TextureId> {
    let side = 4.0 / 3.0;
    let place = egui::Rect::from_min_size(
        Desk::at(area.x, area.y).into(),
        egui::vec2(area.width * side, area.height * side),
    );
    let pictures = desk.stage.pictures().into_iter();
    let mut found = pictures.filter(|(_, rect)| {
        (rect.min - place.min).length() < 1.0 && (rect.max - place.max).length() < 1.0
    });
    found.next().map(|(texture, _)| texture)
}

#[test]
fn inserted_image_is_painted_before_saving() {
    let area = Rect::new(50.0, 200.0, 80.0, 40.0);
    let insert = |desk: &mut Desk, color: [u8; 3]| {
        let image = image::RgbImage::from_pixel(40, 20, image::Rgb(color));
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        let picture = ro_pdf_format::read_picture(bytes.into_inner()).unwrap();
        let model = desk.session.model();
        let edit = model.insert_picture(0, Some(area), picture, "", "");
        desk.session.commit(edit.unwrap()).unwrap();
        let started = Instant::now();
        loop {
            desk.send(Vec::new());
            if let Some(texture) = painted(desk, area) {
                return texture;
            }
            assert!(started.elapsed() < Duration::from_secs(20), "нет рисунка");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let mut desk = Desk::new();
    desk.wait(0);
    let red = insert(&mut desk, [200, 0, 0]);
    let id = desk.session.selection().annotation;
    desk.send(key(Key::Escape, Modifiers::NONE));
    let (x, y) = Desk::at(90.0, 220.0);
    desk.send(click(x, y));
    assert_eq!(desk.session.selection().annotation, id);
    // Новая вставка после отмены получает прежний номер, но рисуется своя.
    assert!(desk.session.undo());
    desk.send(Vec::new());
    assert_eq!(painted(&desk, area), None);
    let blue = insert(&mut desk, [0, 0, 200]);
    assert_eq!(desk.session.selection().annotation, id);
    assert_ne!(red, blue);

    desk.view.toggle_content(&desk.session);
    desk.send(click(x + 200.0, y));
    assert!(desk.session.selection().annotation.is_none());
    desk.send(click(x, y));
    assert_eq!(desk.session.selection().annotation, id);
}

#[test]
fn removed_mark_leaves_the_picture_and_undo_returns_it() {
    let mut desk = Desk::new();
    desk.wait(0);
    let (x, y) = Desk::at(120.0, 290.0);
    desk.send(click(x, y));
    let id = desk.session.selection().annotation.expect("пометка файла");
    let edit = desk.session.model().remove_annotation(0, id).unwrap();
    desk.session.commit(edit).unwrap();
    desk.send(Vec::new());
    // Основа без пометки собирается в фоне, прежняя страница ещё видна.
    assert!(desk.view.is_drawn(desk.session.model(), 0));
    let written = (desk.source.marked)(desk.session.model(), None).unwrap();
    let (_, document) = PdfFile::open(written, Limits::default()).unwrap();
    assert!(document.pages[0].annotations.is_empty());
    desk.session.undo();
    desk.send(Vec::new());
    assert_eq!(desk.session.model().pages[0].annotations.len(), 1);
}

#[test]
fn recognized_word_is_chosen_on_the_page() {
    let mut desk = Desk::new();
    let word = |text: &str, x: f32, confidence| OcrWord {
        text: text.to_owned(),
        rect: Rect::new(x, 200.0, 50.0, 12.0),
        confidence,
        corrected: false,
        line: 0,
    };
    desk.view.review = Some(Review {
        page: 0,
        layer: OcrLayer {
            region: Rect::new(10.0, 190.0, 200.0, 30.0),
            language: "rus".to_owned(),
            words: vec![word("Итого", 20.0, 96.0), word("5O", 90.0, 41.0)],
            turns: 0,
        },
        word: None,
    });
    let (x, y) = Desk::at(100.0, 206.0);
    desk.send(click(x, y));
    assert_eq!(desk.view.review.as_ref().unwrap().word, Some(1));
}

#[test]
fn chosen_mark_is_dragged_and_escape_returns_it() {
    let mut desk = Desk::new();
    desk.wait(0);
    let mut placed = Vec::new();
    let (x, y) = Desk::at(120.0, 290.0);
    desk.send(click(x, y));
    assert!(desk.session.selection().annotation.is_some());
    let mut send = |desk: &mut Desk, events: Vec<Event>| {
        let (view, session) = (&mut desk.view, &mut desk.session);
        desk.stage.frame(events, |ui| {
            let shown = view.show(ui, &desk.kit, session, 1.0, &desk.source);
            placed.extend(shown.placed);
        });
    };
    send(&mut desk, press(x, y));
    send(&mut desk, drag(x + 20.0, y + 20.0));
    send(&mut desk, key(Key::Escape, Modifiers::NONE));
    send(&mut desk, release(x + 20.0, y + 20.0));
    send(&mut desk, press(x, y));
    send(&mut desk, drag(x + 20.0, y + 20.0));
    send(&mut desk, drag(x + 40.0, y + 40.0));
    send(&mut desk, release(x + 40.0, y + 40.0));
    assert!(desk.session.selection().region.is_none());
    let [placed] = placed.as_slice() else {
        panic!("одно перемещение: {placed:?}");
    };
    assert!((placed.rect.x - 130.0).abs() < 0.5 && (placed.rect.width - 50.0).abs() < 0.1);
}

#[test]
fn night_mode_changes_only_the_view_and_returns_to_day_colors_in_the_editor() {
    let mut desk = Desk::new();
    let before = desk.session.model().clone();
    let revision = desk.session.revision();
    let texture = |desk: &mut Desk| {
        desk.send(Vec::new());
        desk.wait(0);
        painted(desk, Rect::new(0., 0., 300., 400.)).expect("изображение первой страницы")
    };
    let day = texture(&mut desk);
    desk.view.night_mode = true;
    let night = texture(&mut desk);
    assert_ne!(day, night);
    desk.view.toggle_content(&desk.session);
    assert_eq!(texture(&mut desk), day);
    desk.view.toggle_content(&desk.session);
    assert_eq!(texture(&mut desk), night);
    desk.view.night_mode = false;
    assert_eq!(texture(&mut desk), day);
    assert_eq!(desk.session.revision(), revision);
    assert_eq!(desk.session.model(), &before);
    assert_eq!(desk.session.undo_depth(), 0);
}

#[test]
fn region_uses_the_release_position_even_without_a_separate_drag_frame() {
    let (x, y) = Desk::at(180., 190.);
    let (left, top) = Desk::at(60., 120.);
    for frames in [
        vec![[press(x, y), drag(left, top), release(left, top), drag(x, y)].concat()],
        vec![[press(x, y), release(left, top)].concat()],
        vec![press(x, y), [drag(left, top), release(left, top)].concat()],
        vec![press(x, y), drag(x - 18., y - 18.), release(left, top)],
    ] {
        let mut desk = Desk::new();
        for frame in frames {
            desk.send(frame);
        }
        let area = desk
            .session
            .selection()
            .region
            .expect("рамка после отпускания");
        assert!(
            (area.x - 60.).abs() < 0.6 && (area.y - 120.).abs() < 0.6,
            "{area:?}"
        );
        assert!(
            (area.width - 120.).abs() < 0.6 && (area.height - 70.).abs() < 0.6,
            "{area:?}"
        );
        // Следующее движение без нажатия не должно менять выделение.
        desk.send(drag(x + 40., y + 40.));
        assert_eq!(desk.session.selection().region, Some(area));
        desk.send(click(x, y));
        assert!(desk.session.selection().region.is_none());
    }
}

#[test]
fn quick_drag_must_begin_on_the_page() {
    let mut desk = Desk::new();
    let (x, y) = Desk::at(120., 190.);
    desk.send([press(40., 40.), drag(x, y), release(x, y)].concat());
    assert_eq!(*desk.session.selection(), Selection::default());
}

#[test]
fn release_after_escape_does_not_restore_the_cancelled_region() {
    let mut desk = Desk::new();
    let (x, y) = Desk::at(30., 80.);
    desk.send(press(x, y));
    desk.send(drag(x + 80., y + 80.));
    assert!(desk.session.selection().region.is_some());
    desk.send(key(Key::Escape, Modifiers::NONE));
    desk.send(release(x + 120., y + 120.));
    assert_eq!(*desk.session.selection(), Selection::default());
}

#[test]
fn pinch_keeps_the_page_under_the_pointer_even_when_the_center_is_on_another_page() {
    let mut desk = Desk::new();
    desk.wait(1);
    // Вторая страница начинается на 561, центр окна ещё на первой.
    let at = egui::pos2(400., 581.);
    desk.view.manual_zoom(Some(at));
    for _ in 0..3 {
        desk.stage.frame(vec![Event::PointerMoved(at)], |ui| {
            desk.view
                .show(ui, &desk.kit, &mut desk.session, 3., &desk.source);
        });
    }
    let pages = desk.stage.pictures();
    assert!(
        pages
            .iter()
            .any(|(_, rect)| (rect.top() + 60. - at.y).abs() < 1.),
        "{pages:?}"
    );
}

#[test]
fn small_pinch_steps_do_not_accumulate_rounding_errors() {
    let mut desk = Desk::new();
    desk.view.resume_at(1);
    desk.send(vec![]);
    desk.wait(1);
    // До указателя 200 точек от начала второй страницы. Проверяем
    // каждый кадр, чтобы обратный жест не скрыл скачок на увеличении.
    let at = egui::pos2(400., 233.);
    for step in (1..=80).chain((0..80).rev()) {
        desk.view.manual_zoom(Some(at));
        let zoom = 1. + step as f32 * 0.001875;
        desk.stage.frame(vec![Event::PointerMoved(at)], |ui| {
            desk.view
                .show(ui, &desk.kit, &mut desk.session, zoom, &desk.source);
        });
        let pages = desk.stage.pictures();
        assert!(
            pages
                .iter()
                .any(|(_, rect)| (rect.top() + 200. * zoom - at.y).abs() <= 1.),
            "{step}: {pages:?}"
        );
    }
}

#[test]
fn pinch_below_a_fitted_page_keeps_its_edge() {
    let mut desk = Desk::with_size(400., 800.);
    desk.view.toggle_fit_page();
    desk.session.select(Selection {
        page: 1,
        ..Default::default()
    });
    desk.send(vec![]);
    desk.wait(1);
    let at = egui::pos2(200., 660.);
    let zoom = desk.view.fitted_zoom().unwrap() * 1.1;
    desk.view.manual_zoom(Some(at));
    desk.stage.frame(vec![Event::PointerMoved(at)], |ui| {
        desk.view
            .show(ui, &desk.kit, &mut desk.session, zoom, &desk.source);
    });
    let pages = desk.stage.pictures();
    assert!(
        pages
            .iter()
            .any(|(_, rect)| (rect.bottom() - 648.).abs() <= 1.),
        "{pages:?}"
    );
}

#[test]
fn pinch_starts_at_the_pointed_pages_scale_and_restores_fitted_scroll() {
    let mut desk = Desk::new();
    let turn = desk.session.model().turn_pages(1..2, 1).unwrap();
    desk.session.commit(turn).unwrap();
    desk.session.select(Selection::default());
    desk.view.toggle_fit_page();
    desk.send(vec![]);
    let at = egui::pos2(400., 550.);
    for _ in 0..10 {
        desk.send(vec![
            Event::PointerMoved(at),
            Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0., -16.),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Trackpad,
                modifiers: Modifiers::NONE,
            },
        ]);
    }
    desk.wait(0);
    desk.wait(1);
    let top = |desk: &Desk| {
        desk.stage
            .pictures()
            .into_iter()
            .find(|(_, r)| r.width() > 700.)
            .unwrap()
            .1
            .top()
    };
    let initial = top(&desk);
    assert!(initial < at.y && initial > 300., "{initial}");
    assert_eq!(desk.view.current_page(), 1);
    let zoom = desk.view.fitted_zoom_at(&desk.session, Some(at)).unwrap();
    assert!((zoom * ro_view_kit::SCREEN_PER_POINT - 572. / 300.).abs() < 0.001);
    for factor in [1.01, 1.02, 1.03] {
        desk.view.manual_zoom(Some(at));
        desk.stage.frame(vec![Event::PointerMoved(at)], |ui| {
            desk.view.show(
                ui,
                &desk.kit,
                &mut desk.session,
                zoom * factor,
                &desk.source,
            );
        });
        assert!((top(&desk) + (at.y - initial) * factor - at.y).abs() <= 1.);
        // Между шагами жеста окно успевает перерисовать готовый растр.
        desk.stage.frame(vec![], |ui| {
            desk.view.show(
                ui,
                &desk.kit,
                &mut desk.session,
                zoom * factor,
                &desk.source,
            );
        });
    }
    assert_eq!(desk.view.previous_view(), Some(1.));
    desk.send(vec![]);
    assert_eq!(desk.view.fit_mode(), Some(ro_pdf_view::FitMode::Page));
    assert!((top(&desk) - initial).abs() <= 1.);
}
