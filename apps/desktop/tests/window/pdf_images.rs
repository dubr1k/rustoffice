//! Две разные вкладки. Системный буфер подменяет только граница egui.
use super::desk::{COMMAND, Desk, folder, options};
use super::fields::{copy, open, saved};
use egui::{ColorImage, Event, Key, OutputCommand, vec2};
use ro_documents::OpenDocument;
use ro_pdf::{Annotation, AnnotationKind, Body, Part, PdfSession};
use ro_shell::Command;
use std::fs;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn session(desk: &Desk) -> &PdfSession {
    let OpenDocument::Pdf(opened) = desk.document() else {
        panic!("не PDF")
    };
    &opened.session
}

fn marks(desk: &Desk) -> &[Annotation] {
    &session(desk).model().pages[0].annotations
}

fn copied(desk: &mut Desk) -> ColorImage {
    let start = Instant::now();
    let mut events = vec![Event::Copy];
    loop {
        let mut image = None;
        desk.stage.frame(std::mem::take(&mut events), |ui| {
            desk.app.show(ui);
            image = ui.ctx().output(|o| {
                o.commands.iter().find_map(|command| {
                    if let OutputCommand::CopyImage(raw) = command {
                        Some(raw.clone())
                    } else {
                        None
                    }
                })
            });
        });
        assert!(desk.stage.copied().is_none(), "в буфер ушёл текст страницы");
        if let Some(raw) = image {
            return raw;
        }
        assert!(
            start.elapsed() < Duration::from_secs(8),
            "{}",
            desk.stage.text()
        );
        std::thread::sleep(Duration::from_millis(3));
    }
}

fn paste(desk: &mut Desk, image: &ColorImage) {
    let count = marks(desk).len();
    assert!(Command::Paste.is_available(Some(desk.document())));
    desk.send(vec![Event::PasteImage(Arc::new(image.clone()))]);
    desk.wait("вставка изображения", |d| {
        marks(d).len() == count + 1
    });
    let mark = marks(desk).last().unwrap();
    assert_eq!(session(desk).selection().annotation, Some(mark.id));
    assert_eq!(mark.kind, AnnotationKind::Stamp);
}

#[test]
fn embedded_photo_crosses_tabs_and_survives_save() {
    let root = folder("pdf-image-transfer");
    let to = copy(&root, "target.pdf");
    let from = copy(&root, "photo.pdf");
    let mut photo = OpenDocument::open(fs::read(&from).unwrap(), &options()).unwrap();
    let OpenDocument::Pdf(opened) = &mut photo else {
        unreachable!()
    };
    let one = opened.session.model().keep_pages(&[2]).unwrap();
    opened.session.commit(one).unwrap();
    let original = photo.write().unwrap();
    fs::write(&from, &original).unwrap();
    let before = fs::read(&to).unwrap();
    let mut desk = open(&root, vec![to.clone(), from.clone()]);
    desk.click_on("photo.pdf");
    desk.wait("фото на экране", |d| {
        d.stage
            .pictures()
            .iter()
            .any(|(_, rect)| rect.width() > 400.)
    });
    let sheet = &session(&desk).model().pages[0];
    let image = sheet.images[0];
    let page = desk
        .stage
        .pictures()
        .into_iter()
        .find(|(_, r)| r.width() > 400.)
        .unwrap()
        .1;
    let pos = page.min + vec2(image.x + 30., image.y + 20.) * page.width() / sheet.width;
    desk.tap(pos.x, pos.y);
    assert_eq!(
        session(&desk).selection().part,
        Some(Part::Image(0)),
        "{}",
        desk.stage.text()
    );
    assert!(Command::Cut.is_available(Some(desk.document())));
    let raw = copied(&mut desk);
    assert_eq!(raw.resolution(), [48, 32]);
    assert_eq!(raw.pixels()[0].to_array(), [120, 170, 220, 255]);
    assert!(!desk.document().is_dirty());
    desk.click_on("target.pdf");
    assert_eq!(session(&desk).model().pages.len(), 4);
    paste(&mut desk, &raw);
    let first = marks(&desk)[0].rect;
    assert!((first.width - image.width).abs() < 0.01);
    assert!((first.height - image.height).abs() < 0.01);
    assert!((first.width / first.height - 1.5).abs() < 0.001);
    assert_eq!(copied(&mut desk), raw);
    paste(&mut desk, &raw);
    assert_ne!(marks(&desk)[1].rect, first);
    desk.press(Key::Z, COMMAND);
    assert_eq!(marks(&desk).len(), 1);
    desk.press(Key::Z, COMMAND | egui::Modifiers::SHIFT);
    assert_eq!(marks(&desk).len(), 2);
    desk.press(Key::Z, COMMAND);
    desk.press(Key::S, COMMAND);
    saved(&mut desk, &to, &before);
    assert_eq!(fs::read(from).unwrap(), original);
    let OpenDocument::Pdf(reopened) =
        OpenDocument::open(fs::read(to).unwrap(), &options()).unwrap()
    else {
        unreachable!()
    };
    let sheet = &reopened.session.model().pages[0];
    assert!(sheet.plain_text().contains("Delivery report"));
    assert_eq!(sheet.annotations.len(), 1);
    let pixels = reopened
        .file
        .extract_stamp(sheet, &sheet.annotations[0])
        .unwrap();
    assert_eq!(pixels.size(), (48, 32));
    assert_eq!(
        ColorImage::from_rgba_unmultiplied([48, 32], pixels.rgba()),
        raw
    );
}

#[test]
fn rotate_stamp_and_refuse_cut_if_clipboard_cannot_confirm() {
    let root = folder("pdf-stamp-tools");
    let mut desk = open(&root, vec![copy(&root, "stamp.pdf")]);
    let raw = ColorImage::from_rgba_unmultiplied([80, 40], &[18, 80, 54, 255].repeat(3200));
    paste(&mut desk, &raw);
    desk.click_on("Повернуть вправо");
    desk.wait(
        "поворот штампа",
        |d| matches!(&marks(d)[0].body, Body::Picture(p) if p.width == 40 && p.height == 80),
    );
    assert_eq!(copied(&mut desk).resolution(), [40, 80]);
    desk.press(Key::Z, COMMAND);
    assert_eq!(copied(&mut desk), raw);
    desk.send(vec![Event::Cut]);
    desk.wait("отказ вырезания", |d| {
        d.sees("Буфер обмена недоступен")
    });
    assert_eq!(marks(&desk).len(), 1);
}

#[test]
fn text_is_pasted_as_a_movable_annotation_and_never_cut_as_a_page() {
    let root = folder("pdf-paste-text");
    let mut desk = open(&root, vec![copy(&root, "text.pdf")]);
    let note = "Сверить итог";
    desk.send(vec![Event::Paste(note.to_owned())]);
    assert_eq!(marks(&desk)[0].kind, AnnotationKind::TextBox);
    assert_eq!(desk.copy(Event::Copy), note);
    assert!(!Command::Cut.is_available(Some(desk.document())));
    desk.send(vec![Event::Cut]);
    assert_eq!(marks(&desk).len(), 1);
    desk.press(Key::Z, COMMAND);
    assert!(marks(&desk).is_empty());
}

fn margin_points(desk: &mut Desk) -> (egui::Pos2, egui::Pos2) {
    desk.wait("страница на экране", |d| {
        d.stage
            .pictures()
            .iter()
            .any(|(_, rect)| rect.width() > 400.)
    });
    let sheet = &session(desk).model().pages[0];
    let page = desk
        .stage
        .pictures()
        .into_iter()
        .find(|(_, r)| r.width() > 400.)
        .unwrap()
        .1;
    let scale = page.width() / sheet.width;
    let start = page.min + vec2(15., 12.) * scale;
    let end = start + vec2(36., 18.) * scale;
    (start, end)
}

fn select_margin(desk: &mut Desk) {
    let (start, end) = margin_points(desk);
    desk.send(ro_stage::press(start.x, start.y));
    desk.send(ro_stage::drag(end.x, end.y));
    desk.send(ro_stage::release(end.x, end.y));
}

#[test]
fn pdf_link_region_creates_a_destination_and_can_be_undone() {
    let root = folder("pdf-link");
    let mut desk = open(&root, vec![copy(&root, "for-link.pdf")]);
    select_margin(&mut desk);
    let area = session(&desk).selection().region.unwrap();
    desk.click_on("Добавить ссылку…");
    desk.click_on("Страница");
    desk.click_on("Создать ссылку");
    assert_eq!(session(&desk).model().pages[0].links[0].rect, area);
    desk.click_on("Удалить ссылку");
    assert!(session(&desk).model().pages[0].links.is_empty());
    desk.press(Key::Z, COMMAND);
    assert_eq!(session(&desk).model().pages[0].links.len(), 1);
    desk.press(Key::Z, COMMAND);
    assert!(!desk.document().is_dirty());
}

#[test]
fn pdf_processing_settings_and_page_preview_do_not_change_the_source() {
    let root = folder("pdf-settings");
    let mut desk = open(&root, vec![copy(&root, "for-processing.pdf")]);
    desk.click_on("Страницы и сканы");
    desk.wait(
        "видна команда сохранения копии",
        |d| d.sees("Сохранить копию PDF…"),
    );
    desk.click_on("Все");
    let preview = |desk: &Desk| {
        desk.stage
            .pictures()
            .into_iter()
            .map(|(_, rect)| rect)
            .find(|r| r.min.x > 600. && (r.height() - 178.).abs() < 1.)
    };
    desk.wait(
        "видна миниатюра в инспекторе",
        |desk| preview(desk).is_some(),
    );
    let rect = preview(&desk).unwrap();
    let from = rect.min + rect.size() * 0.1;
    let to = rect.max - rect.size() * 0.1;
    // Быстрый жест на трекпаде может попасть в один кадр целиком.
    desk.send(
        [
            ro_stage::press(from.x, from.y),
            ro_stage::drag(to.x, to.y),
            ro_stage::release(to.x, to.y),
        ]
        .concat(),
    );
    assert!(
        desk.sees("29.7") && !desk.sees("5.0\n мм"),
        "{}",
        desk.stage.text()
    );
    let from = rect.max - rect.size() * 0.2;
    desk.send(ro_stage::press(from.x, from.y));
    desk.send(ro_stage::drag(rect.left(), rect.top()));
    desk.send(ro_stage::release(rect.left(), rect.top()));
    assert!(
        desk.sees("59.4") && desk.sees("0.0\n мм"),
        "{}",
        desk.stage.text()
    );
    desk.click_on("Обрезать страницы");
    desk.click_on("Разделить разворот");
    assert!(desk.sees("Только сканы на весь лист"));
    assert!(!desk.document().is_dirty());
}

#[test]
fn drag_a_corner_to_correct_scan_perspective_and_reset_it() {
    let root = folder("pdf-perspective");
    let mut desk = open(&root, vec![copy(&root, "perspective.pdf")]);
    desk.click_on("Страницы и сканы");
    desk.wait("видна команда обрезки", |d| {
        d.sees("Обрезать страницы")
    });
    desk.click_on("Обрезать страницы");
    desk.click_on("Исправить перспективу");
    let thumbnail = |d: &Desk| {
        d.stage
            .pictures()
            .into_iter()
            .map(|(_, rect)| rect)
            .find(|r| r.min.x > 600. && (r.height() - 178.).abs() < 1.)
    };
    desk.wait("углы и миниатюра", |d| {
        d.sees("Координаты углов") && thumbnail(d).is_some()
    });
    let paper = thumbnail(&desk).unwrap();
    assert!(!desk.sees("Сбросить углы"));
    let from = paper.min + paper.size() * 0.02;
    let to = paper.min + paper.size() * 0.15;
    desk.send(
        [
            ro_stage::press(from.x, from.y),
            ro_stage::drag(to.x, to.y),
            ro_stage::release(to.x, to.y),
        ]
        .concat(),
    );
    assert!(desk.sees("Сбросить углы"), "{}", desk.stage.text());
    assert!(!desk.sees("Проверьте порядок"));
    desk.click_on("Сбросить углы");
    desk.send(Vec::new());
    assert!(!desk.sees("Сбросить углы"));
    assert!(!desk.document().is_dirty());
}

#[test]
fn drag_across_empty_margin_copies_only_the_selected_area() {
    let root = folder("pdf-margin");
    let mut desk = open(&root, vec![copy(&root, "region.pdf")]);
    select_margin(&mut desk);
    let area = session(&desk).selection().region.unwrap();
    let raw = copied(&mut desk);
    let [width, height] = raw.resolution();
    assert!((width as f32 - area.width * 3.).abs() <= 2.);
    assert!((height as f32 - area.height * 3.).abs() <= 2.);
    assert!(!desk.document().is_dirty());
    paste(&mut desk, &raw);
    let placed = marks(&desk)[0].rect;
    assert!((placed.x - area.x).abs() < 1.);
    assert!((placed.y - area.y).abs() < 1.);
}

#[test]
fn fast_drag_copies_an_empty_margin_in_one_frame() {
    let root = folder("pdf-quick-region");
    let mut desk = open(&root, vec![copy(&root, "quick.pdf")]);
    let (start, end) = margin_points(&mut desk);
    desk.send(
        [
            ro_stage::press(start.x, start.y),
            ro_stage::drag(end.x, end.y),
            ro_stage::release(end.x, end.y),
        ]
        .concat(),
    );
    let area = session(&desk)
        .selection()
        .region
        .expect("быстрое выделение области PDF");
    assert!(
        (area.width - 36.).abs() < 1. && (area.height - 18.).abs() < 1.,
        "{area:?}"
    );
    let [width, height] = copied(&mut desk).resolution();
    assert!((width as f32 - area.width * 3.).abs() <= 2.);
    assert!((height as f32 - area.height * 3.).abs() <= 2.);
    assert!(!desk.document().is_dirty());
}

#[derive(Debug)]
struct DropPath(std::path::PathBuf);

impl egui::DroppedFile for DropPath {
    fn path(&self) -> &std::path::Path {
        &self.0
    }

    fn bytes(&self) -> Result<Vec<u8>, String> {
        panic!("Файл нужно читать с ограничением размера в фоне")
    }
}

#[test]
fn dropped_photo_is_a_picture_not_a_utf8_document() {
    let root = folder("pdf-dropped-image");
    let path = copy(&root, "drop.pdf");
    let before = fs::read(&path).unwrap();
    let mut desk = open(&root, vec![path.clone()]);
    for (n, ext) in ["PNG", "jpeg"].iter().enumerate() {
        let photo = root.join(format!("Пример фото.{ext}"));
        image::RgbImage::new(120, 60).save(&photo).unwrap();
        let mut drop = Some(Arc::new(DropPath(photo)));
        desk.stage.frame(Vec::new(), |ui| {
            if let Some(file) = drop.take() {
                ui.input_mut(|i| i.raw.dropped_files.push(file));
            }
            desk.app.show(ui);
        });
        desk.wait("вставка файла", |d| {
            marks(d).len() > n || d.sees("UTF-8")
        });
        assert_eq!(marks(&desk).len(), n + 1, "{}", desk.stage.text());
        assert_eq!(desk.app.window().tabs().len(), 1);
    }
    desk.press(Key::S, COMMAND);
    saved(&mut desk, &path, &before);
    let OpenDocument::Pdf(pdf) = OpenDocument::open(fs::read(path).unwrap(), &options()).unwrap()
    else {
        unreachable!()
    };
    let sheet = &pdf.session.model().pages[0];
    assert_eq!(sheet.annotations.len(), 2);
    for mark in &sheet.annotations {
        assert_eq!(
            pdf.file.extract_stamp(sheet, mark).unwrap().size(),
            (120, 60)
        );
    }
}

#[test]
fn stamp_corner_shrinks_then_grows_in_a_single_frame() {
    let root = folder("pdf-stamp-grip");
    let mut desk = open(&root, vec![copy(&root, "resize.pdf")]);
    let raw = ColorImage::from_rgba_unmultiplied([160, 80], &[18, 80, 54, 255].repeat(12800));
    paste(&mut desk, &raw);
    let original = marks(&desk)[0].rect;
    for (n, factor) in [0.5, 1.0].into_iter().enumerate() {
        let page = desk
            .stage
            .pictures()
            .into_iter()
            .find(|(_, r)| r.width() > 400.)
            .unwrap()
            .1;
        let scale = page.width() / session(&desk).model().pages[0].width;
        let rect = marks(&desk)[0].rect;
        let from = page.min + vec2(rect.right(), rect.bottom()) * scale;
        let to = from + vec2((original.width * factor - rect.width) * scale, 0.);
        let mut events = ro_stage::press(from.x, from.y);
        events.extend(ro_stage::drag(to.x, to.y));
        events.extend(ro_stage::release(to.x, to.y));
        events.push(Event::PointerMoved(page.min));
        desk.send(events);
        let after = marks(&desk)[0].rect;
        assert!(
            (after.width - original.width * factor).abs() < 0.1,
            "{n}: {after:?} {original:?}"
        );
        assert!((after.height - original.height * factor).abs() < 0.1);
        assert_eq!((after.x, after.y), (original.x, original.y));
    }
    desk.press(Key::Z, COMMAND);
    assert!((marks(&desk)[0].rect.width - original.width * 0.5).abs() < 0.1);
    desk.press(Key::Z, COMMAND);
    assert_eq!(marks(&desk)[0].rect, original);
}

#[test]
fn review_uses_configured_author_for_notes_and_images() {
    let root = folder("pdf-author");
    fs::create_dir_all(root.join("state")).unwrap();
    fs::write(
        root.join("state/settings.json"),
        r#"{"author":"Ольга","inspector":false}"#,
    )
    .unwrap();
    let pdf = copy(&root, "notes.pdf");
    let before = fs::read(&pdf).unwrap();
    let mut desk = open(&root, vec![pdf.clone()]);
    desk.choose("Рецензирование");
    select_margin(&mut desk);
    assert!(session(&desk).selection().region.is_some());
    desk.click_on("Заметка");
    assert_eq!(marks(&desk).len(), 1);
    desk.send(vec![Event::Text("Уточнить".into())]);
    assert_eq!(marks(&desk)[0].contents, "Уточнить");
    assert_eq!(marks(&desk)[0].author, "Ольга");
    desk.click_on("Пометки");
    desk.send(vec![Event::Paste("Описание".into())]);
    assert_eq!(marks(&desk)[1].author, "Ольга");
    let raw = ColorImage::from_rgba_unmultiplied([80, 40], &[50, 70, 90, 255].repeat(3200));
    paste(&mut desk, &raw);
    assert_eq!(marks(&desk)[2].author, "Ольга");
    desk.press(Key::S, COMMAND);
    saved(&mut desk, &pdf, &before);
    let OpenDocument::Pdf(opened) = OpenDocument::open(fs::read(pdf).unwrap(), &options()).unwrap()
    else {
        unreachable!()
    };
    let notes = &opened.session.model().pages[0].annotations;
    assert_eq!(notes.len(), 3);
    assert!(notes.iter().all(|note| note.author == "Ольга"));
}
