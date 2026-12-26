//! Переходы по номеру страницы и пометкам PDF через окно.

use super::desk::{COMMAND, Desk, folder, options};
use super::fields::{click_named, copy, open};
use egui::{Key, Modifiers, accesskit::Role};
use ro_documents::OpenDocument;
use ro_pdf::{AnnotationKind, PdfSession, Rect};
use ro_stage::text;
use std::fs;

fn session(desk: &Desk) -> &PdfSession {
    let OpenDocument::Pdf(opened) = desk.document() else {
        panic!("не открыт PDF");
    };
    &opened.session
}

#[test]
fn remembers_pdf_view_per_file_across_tab_close_and_restart() {
    let root = folder("pdf-reading-position");
    let one = copy(&root, "first.pdf");
    let two = copy(&root, "second.pdf");
    let original = fs::read(&one).unwrap();
    let mut desk = open(&root, vec![one.clone()]);
    desk.click_on("100 %");
    desk.click_on("150 %");
    desk.choose("Страница целиком");
    desk.press(Key::End, Modifiers::NONE);
    desk.wait("последний лист", |d| d.sees("Страница 4 из 4"));
    desk.choose("Закрыть «first.pdf»");
    desk.wait("закрытие вкладки", |d| {
        d.app.window().tabs().is_empty()
    });
    desk.click_on("first.pdf");
    desk.wait(
        "возврат к четвёртой странице",
        |d| d.app.window().active().is_some() && d.sees("Страница 4 из 4"),
    );
    assert!(!desk.sees("150 %"));
    assert!(!desk.document().is_dirty());
    drop(desk);

    let desk = open(&root, vec![two]);
    assert_eq!(session(&desk).selection().page, 0);
    assert!(desk.sees("100 %"));
    drop(desk);
    let mut desk = open(&root, vec![one.clone()]);
    desk.wait("позиция после запуска", |d| {
        d.sees("Страница 4 из 4")
    });
    assert!(!desk.sees("150 %"));
    desk.choose("Страница целиком");
    assert!(desk.sees("150 %"));
    assert!(!desk.document().is_dirty());
    assert_eq!(fs::read(one).unwrap(), original);
}

#[test]
fn closing_pdf_in_reading_mode_resumes_without_leaving_the_show() {
    let root = folder("pdf-reading-close");
    let path = copy(&root, "book.pdf");
    let mut desk = open(&root, vec![path.clone()]);
    desk.choose("Чтение в окне");
    desk.press(Key::End, Modifiers::NONE);
    assert!(desk.sees("Страница 4 из 4"));
    assert!(!desk.document().is_dirty());
    drop(desk);
    let mut desk = open(&root, vec![path]);
    desk.wait(
        "последний лист из режима чтения",
        |d| d.sees("Страница 4 из 4") && session(d).selection().page == 3,
    );
    assert!(!desk.document().is_dirty());
}

#[test]
fn fit_page_shows_the_whole_leaf_until_manual_zoom() {
    let root = folder("pdf-fit-page");
    let mut desk = open(&root, vec![copy(&root, "fit.pdf")]);
    let zoom = |d: &Desk| {
        d.stage
            .text()
            .lines()
            .find_map(|line| line.strip_suffix(" %")?.parse::<f32>().ok())
            .expect("процент масштаба")
            / 100.
    };
    let fits = |d: &Desk, number: usize| {
        if session(d).selection().page + 1 != number || !d.sees(&format!("Страница {number} из 4"))
        {
            return false;
        }
        let tree = d.stage.accessibility().unwrap();
        let bounds = |name| {
            let (_, node) = tree
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(name))
                .unwrap();
            node.bounds().unwrap()
        };
        let left = bounds("Ширина левой панели");
        let right = bounds("Ширина инспектора");
        let viewport = egui::Rect::from_min_max(
            egui::pos2(left.x1 as f32, left.y0 as f32),
            egui::pos2(right.x0 as f32, left.y1 as f32),
        );
        let page = &session(d).model().pages[number - 1];
        let size = egui::vec2(page.width, page.height) * (zoom(d) * ro_view_kit::SCREEN_PER_POINT);
        d.stage.pictures().into_iter().any(|(_, rect)| {
            (rect.size() - size).abs().max_elem() <= 7.
                && viewport.contains_rect(rect)
                && (rect.size() / viewport.size()).max_elem() > 0.9
        })
    };
    desk.choose("Кратко");
    desk.click_on("Страница 3");
    desk.wait("переход к третьей странице", |d| {
        d.sees("Страница 3 из 4")
    });
    desk.choose("Страница целиком");
    desk.wait("книжная страница целиком", |d| {
        fits(d, 3)
    });
    let portrait = zoom(&desk);
    desk.click_on("Страница 4");
    desk.wait("альбомная страница целиком", |d| {
        fits(d, 4)
    });
    let landscape = zoom(&desk);
    assert!(landscape > portrait);
    desk.choose("Закрыть инспектор");
    desk.wait(
        "лист увеличился после закрытия панели",
        |d| zoom(d) > landscape,
    );
    assert_eq!(session(&desk).selection().page, 3);
    desk.press(Key::Num2, COMMAND);
    desk.wait("снова подогнан под панели", |d| {
        fits(d, 4)
    });
    desk.choose("Страница целиком");
    assert_eq!(zoom(&desk), 1.);
    assert_eq!(session(&desk).selection().page, 3);
    desk.click_on("100 %");
    desk.click_on("Страница целиком");
    desk.wait("подгонка из меню масштаба", |d| {
        fits(d, 4)
    });
    desk.choose("Увеличить");
    assert!(zoom(&desk) > landscape);
    assert_eq!(session(&desk).selection().page, 3);
    let manual = zoom(&desk);
    desk.choose("Закрыть инспектор");
    assert_eq!(zoom(&desk), manual);
    desk.choose("Страница целиком");
    desk.send(vec![
        egui::Event::PointerMoved(egui::pos2(640., 400.)),
        egui::Event::Zoom(0.1),
    ]);
    assert_eq!(zoom(&desk), 0.25);
    assert!(!desk.document().is_dirty());
}

#[test]
fn reading_spreads_fits_both_pages_and_resumes_at_the_last_leaf() {
    let root = folder("pdf-reading-spreads");
    let mut desk = open(&root, vec![copy(&root, "spread.pdf")]);
    desk.click_on("Разворот");
    desk.wait("оба листа целиком", |d| {
        d.sees("Страницы 1–2 из 4")
            && d.stage
                .pictures()
                .iter()
                .filter(|(_, r)| r.height() > 270.)
                .count()
                == 2
    });
    desk.press(Key::ArrowRight, Modifiers::NONE);
    assert!(desk.sees("Страницы 3–4 из 4"));
    desk.click_on("Две страницы");
    assert!(desk.sees("Страница 3 из 4"));
    desk.press(Key::End, Modifiers::NONE);
    assert!(desk.sees("Страница 4 из 4"));
    desk.press(Key::Escape, Modifiers::NONE);
    desk.wait("выход к четвёртой странице", |d| {
        session(d).selection().page == 3 && d.sees("Изменить PDF")
    });
    assert!(!desk.document().is_dirty());
    desk.click_on("Показ PDF");
    desk.press(Key::Home, Modifiers::NONE);
    desk.press(Key::Space, Modifiers::NONE);
    desk.press(Key::Escape, Modifiers::NONE);
    desk.wait(
        "выход из показа ко второй странице",
        |d| session(d).selection().page == 1 && d.sees("Изменить PDF"),
    );
    assert!(!desk.document().is_dirty());
}

#[test]
fn window_reading_supports_separate_cover_and_horizontal_swipes() {
    use egui::{Event, MouseWheelSource, MouseWheelUnit, TouchPhase, vec2};

    let root = folder("pdf-reading-window");
    let mut desk = open(&root, vec![copy(&root, "book.pdf")]);
    desk.choose("Чтение в окне");
    assert!(desk.sees("Во весь экран") && desk.sees("Страница 1 из 4"));
    desk.click_on("Две страницы");
    assert!(desk.sees("Страницы 1–2 из 4"));
    desk.click_on("Обложка отдельно");
    assert!(desk.sees("Страница 1 из 4"));
    let swipe = |source, phase, x| Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: vec2(x, 0.),
        phase,
        source,
        modifiers: Modifiers::NONE,
    };
    let pad = MouseWheelSource::Trackpad;
    desk.send(vec![swipe(pad, TouchPhase::Start, -18.)]);
    assert!(desk.sees("Страница 1 из 4"));
    desk.send(vec![swipe(pad, TouchPhase::Move, -32.)]);
    assert!(desk.sees("Страницы 2–3 из 4"));
    desk.send(vec![
        swipe(pad, TouchPhase::Move, -200.),
        swipe(pad, TouchPhase::End, 0.),
        swipe(MouseWheelSource::Momentum, TouchPhase::Start, -300.),
    ]);
    assert!(desk.sees("Страницы 2–3 из 4"));
    desk.send(vec![Event::MouseWheel {
        unit: MouseWheelUnit::Line,
        delta: vec2(0., -1.),
        phase: TouchPhase::Move,
        source: MouseWheelSource::Wheel,
        modifiers: Modifiers::NONE,
    }]);
    assert!(desk.sees("Страница 4 из 4"));
    desk.send(vec![swipe(pad, TouchPhase::Start, 72.)]);
    assert!(desk.sees("Страницы 2–3 из 4"));
    desk.press(Key::ArrowLeft, Modifiers::NONE);
    assert!(desk.sees("Страница 1 из 4"));
    desk.press(Key::ArrowRight, Modifiers::NONE);
    desk.press(Key::D, Modifiers::NONE);
    assert!(desk.sees("Страница 2 из 4"));
    desk.press(Key::Escape, Modifiers::NONE);
    desk.wait(
        "возврат к прочитанной странице",
        |d| session(d).selection().page == 1 && d.sees("Страница 2 из 4") && d.sees("Изменить PDF"),
    );
    assert!(!desk.document().is_dirty());
}

#[test]
fn page_number_rejects_out_of_range_and_moves_on_enter() {
    let root = folder("pdf-page-number");
    let path = copy(&root, "numbers.pdf");
    let mut desk = open(&root, vec![path]);
    desk.click_on("Страница 1 из 4");
    desk.send(text("5"));
    desk.press(Key::Enter, Modifiers::NONE);
    assert!(
        desk.sees("Введите число от 1 до 4"),
        "{}",
        desk.stage.text()
    );
    assert_eq!(session(&desk).selection().page, 0);
    desk.press(Key::A, COMMAND);
    desk.send(text("3"));
    desk.press(Key::Enter, Modifiers::NONE);
    desk.wait("прокрутка к странице 3", |desk| {
        desk.sees("Страница 3 из 4")
    });
    assert_eq!(session(&desk).selection().page, 2);
    assert!(!desk.document().is_dirty());
}

#[test]
fn annotations_filter_by_author_and_text_and_select_the_right_page() {
    let root = folder("pdf-annotation-navigation");
    let path = copy(&root, "annotations.pdf");
    let mut document = OpenDocument::open(fs::read(&path).unwrap(), &options()).unwrap();
    let OpenDocument::Pdf(opened) = &mut document else {
        panic!("не открыт PDF");
    };
    for (page, author, note) in [(0, "Олег", "Сумма"), (2, "Анна", "Сверить")] {
        let session = &mut opened.session;
        let area = Rect::new(72., 90., 24., 24.);
        let edit = session
            .model()
            .annotate(page, AnnotationKind::Note, area, note, author);
        session.commit(edit.unwrap()).unwrap();
    }
    fs::write(&path, document.write().unwrap()).unwrap();
    let mut desk = open(&root, vec![path]);
    let first = "Стр. 1 · Заметка · Сумма · Олег";
    let third = "Стр. 3 · Заметка · Сверить · Анна";
    assert!(
        desk.sees(first) && desk.sees(third),
        "{}",
        desk.stage.text()
    );
    click_named(&mut desk, Role::TextInput, "Текст или автор");
    desk.send(text("АННА"));
    assert!(!desk.sees(first) && desk.sees(third));
    desk.press(Key::A, COMMAND);
    desk.send(text("сумма"));
    assert!(desk.sees(first) && !desk.sees(third));
    desk.press(Key::A, COMMAND);
    desk.send(text("сверить"));
    desk.click_on(third);
    desk.wait("прокрутка к пометке", |desk| {
        desk.sees("Страница 3 из 4")
    });
    let session = session(&desk);
    assert_eq!(session.selection().page, 2);
    let mark = &session.model().pages[2].annotations[0];
    assert_eq!(session.selection().annotation, Some(mark.id));
    assert!(!desk.document().is_dirty());
}

#[test]
fn reverse_only_selected_pages_and_undo_in_one_step() {
    let root = folder("pdf-reverse-selection");
    let path = copy(&root, "reverse.pdf");
    let mut desk = open(&root, vec![path]);
    let reverse = ro_shell::Action::from(ro_shell::actions::PageAction::Reverse);
    let order = |desk: &Desk| {
        let pages = &session(desk).model().pages;
        pages
            .iter()
            .map(|page| page.source.clone())
            .collect::<Vec<_>>()
    };
    let original = order(&desk);
    desk.choose("Кратко");
    desk.click_on("Страница 2");
    desk.wait("прокрутка ко второй странице", |d| d.sees("Страница 2 из"));
    assert!(!desk.app.window().can_run(&reverse));
    let third = desk.stage.find("Страница 3").unwrap().center();
    desk.send(ro_stage::click_with(third.x, third.y, Modifiers::SHIFT));
    assert_eq!(session(&desk).selection().pages(), 1..3);
    assert!(desk.app.window().can_run(&reverse));
    desk.open_commands();
    desk.send(text("Обратить порядок выделенных страниц"));
    desk.press(Key::Enter, Modifiers::NONE);
    let mut reversed = original.clone();
    reversed.swap(1, 2);
    assert_eq!(order(&desk), reversed);
    assert_eq!(session(&desk).selection().pages(), 1..3);
    assert!(desk.document().is_dirty());
    desk.press(Key::Z, COMMAND);
    assert_eq!(order(&desk), original);
    assert!(!desk.document().is_dirty());
}

const SELECTED_OCR: &str = "Распознать выбранные страницы";

#[test]
fn selected_ocr_depends_on_scans_inside_the_selection() {
    let root = folder("pdf-ocr-selection");
    let path = copy(&root, "scans.pdf");
    let mut desk = open(&root, vec![path]);
    desk.choose("Кратко");
    // У F01 первая страница текстовая, вторая — скан.
    for (number, enabled) in [(1, false), (2, true), (1, false)] {
        desk.click_on(&format!("Страница {number}"));
        desk.click_on("OCR");
        let tree = desk.stage.accessibility().unwrap();
        let button = tree
            .nodes
            .iter()
            .find(|(_, node)| node.label() == Some(SELECTED_OCR));
        assert_eq!(!button.unwrap().1.is_disabled(), enabled);
        desk.press(Key::Escape, Modifiers::NONE);
    }
    assert!(!desk.document().is_dirty());
}

#[test]
#[ignore = "требуется Tesseract с языками rus и eng"]
fn selected_ocr_skips_the_other_scan_and_undo_removes_the_layer() {
    let root = folder("pdf-ocr-one-scan");
    let path = copy(&root, "scans.pdf");
    let mut desk = open(&root, vec![path]);
    desk.choose("Кратко");
    desk.click_on("Страница 2");
    desk.click_on("OCR");
    desk.click_on(SELECTED_OCR);
    desk.wait("слой распознавания", |desk| {
        desk.document().is_dirty()
    });
    let pages = &session(&desk).model().pages;
    assert!(!pages[1].ocr[0].words.is_empty());
    assert!(pages[0].ocr.is_empty() && pages[2].ocr.is_empty() && pages[3].ocr.is_empty());
    desk.press(Key::Z, COMMAND);
    assert!(!desk.document().is_dirty());
    assert!(
        session(&desk)
            .model()
            .pages
            .iter()
            .all(|page| page.ocr.is_empty())
    );
}

#[test]
fn calibrated_measurements_stay_in_their_pdf_tab() {
    let root = folder("pdf-drawing-scale");
    let one = copy(&root, "one.pdf");
    let two = copy(&root, "two.pdf");
    let mut desk = open(&root, vec![one, two]);
    let first = desk.app.window().active().unwrap().name.clone();
    let other = if first == "one.pdf" {
        "two.pdf"
    } else {
        "one.pdf"
    };
    desk.click_on("Измерить на чертеже");
    desk.click_on("Калибровка");
    let page = desk
        .stage
        .pictures()
        .into_iter()
        .find(|(_, rect)| rect.size().min_elem() > 400.)
        .unwrap()
        .1;
    let a = page.min + egui::vec2(100., 100.);
    desk.tap(a.x, a.y);
    desk.tap(a.x + 120., a.y);
    click_named(&mut desk, Role::TextInput, "Известная длина, мм");
    desk.send(text("100"));
    desk.click_on("Задать масштаб");
    desk.tap(a.x, a.y);
    desk.tap(a.x + 60., a.y);
    assert!(desk.sees("Длина 50 мм"), "{}", desk.stage.text());
    desk.click_on(other);
    assert!(desk.sees("Измерить на чертеже"));
    assert!(!desk.document().is_dirty());
    desk.click_on(&first);
    assert!(desk.sees("Длина 50 мм"));
    desk.press(Key::Escape, Modifiers::NONE);
    assert!(desk.sees("Измерить на чертеже"));
    assert!(!desk.document().is_dirty());
}
