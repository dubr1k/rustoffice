use super::*;
use ro_documents::OpenOptions;
use ro_pdf::{Caption, Point, Selection};
use ro_stage::{Stage, click};

const L: Language = Language::Russian;

fn pdf() -> OpenDocument {
    let bytes = include_bytes!("../../../../fixtures/synthetic/F01.pdf");
    OpenDocument::open(bytes.as_slice(), &OpenOptions::default()).unwrap()
}

#[test]
fn remember_drawing_use_in_another_tab_undo_and_remove() {
    let mut window = Window::new(L);
    let mut source = pdf();
    let OpenDocument::Pdf(opened) = &mut source else {
        unreachable!()
    };
    let s = &mut opened.session;
    let ink = Ink::stroke(
        &[
            Point { x: 20., y: 30. },
            Point { x: 60., y: 45. },
            Point { x: 100., y: 20. },
        ],
        2.,
    );
    let tx = s
        .model()
        .draw(0, ink, [20, 40, 90], Caption::default())
        .unwrap();
    s.commit(tx).unwrap();
    window.open("source.pdf", None, source);

    let mut stamps = Stamps::default();
    let mut stage = Stage::new(340., 650.);
    let mut output = Vec::new();
    let mut show =
        |ui: &mut egui::Ui| stamps.show(ui, L, window.active().unwrap(), None, &mut output);
    stage.frame(Vec::new(), &mut show);
    let at = stage.find("Запомнить рисунок").unwrap().center();
    stage.frame(click(at.x, at.y), &mut show);
    assert_eq!(stamps.saved.len(), 1);

    window.open("target.pdf", None, pdf());
    let mut show =
        |ui: &mut egui::Ui| stamps.show(ui, L, window.active().unwrap(), None, &mut output);
    stage.frame(Vec::new(), &mut show);
    let at = stage.find("Вставить").unwrap().center();
    stage.frame(click(at.x, at.y), &mut show);
    let [crate::request::Request::InsertStamp(target, page, id)] = output[..] else {
        panic!()
    };
    stamps.insert(&mut window, target, page, id, L).unwrap();
    assert!(stamps.insert(&mut window, target, page, id, L).is_err());
    let OpenDocument::Pdf(opened) = &mut window.tab_mut(target.tab).unwrap().document else {
        unreachable!()
    };
    let s = &mut opened.session;
    let note = s.model().pages[0].annotations.last().unwrap();
    assert_eq!(note.color, [20, 40, 90]);
    assert!(matches!(&note.body, Body::Ink(_)));
    assert!(s.undo());

    let mut show =
        |ui: &mut egui::Ui| stamps.show(ui, L, window.active().unwrap(), None, &mut output);
    stage.frame(Vec::new(), &mut show);
    let at = stage.find("Удалить из списка").unwrap().center();
    stage.frame(click(at.x, at.y), &mut show);
    assert!(stamps.saved.is_empty());
}

#[test]
fn reuses_picture_without_annotation_details_and_rejects_redactions() {
    let mut source = pdf();
    let OpenDocument::Pdf(opened) = &mut source else {
        unreachable!()
    };
    let s = &mut opened.session;
    let image = ro_documents::read_picture(
        include_bytes!("../../../../tools/fixtures/assets/picture.png").to_vec(),
    )
    .unwrap();
    let area = Rect::new(10., 10., 140., 100.);
    let tx = s
        .model()
        .insert_picture(0, Some(area), image.clone(), "private", "author")
        .unwrap();
    s.commit(tx).unwrap();
    let page = &s.model().pages[0];
    let mark = page.annotations.last().unwrap();
    let mut stamps = Stamps::default();
    let mut foreign = mark.clone();
    foreign.origin = Some((1, 0));
    assert!(stamps.remember(page, &foreign, L).is_err());
    let mut oversized = mark.clone();
    if let Body::Picture(pic) = &mut oversized.body {
        pic.width = u32::MAX;
    }
    assert!(stamps.remember(page, &oversized, L).is_err());
    let mut blocked = page.clone();
    blocked.annotations.last_mut().unwrap().kind = AnnotationKind::Redaction;
    assert!(stamps.remember(&blocked, mark, L).is_err());
    for _ in 0..LIMIT {
        stamps.remember(page, mark, L).unwrap();
    }
    assert!(stamps.remember(page, mark, L).is_err());

    let mut window = Window::new(L);
    let mut destination = pdf();
    let OpenDocument::Pdf(opened) = &mut destination else {
        unreachable!()
    };
    let redaction = opened
        .session
        .model()
        .annotate(0, AnnotationKind::Redaction, area, "", "")
        .unwrap();
    opened.session.commit(redaction).unwrap();
    opened.session.select(Selection {
        region: Some(area),
        ..Selection::default()
    });
    window.open("other.pdf", None, destination);
    let target = window.active().unwrap().target();
    assert_eq!(
        stamps.insert(&mut window, target, 0, 1, L),
        Err(BLOCKED.localize(L))
    );
    let OpenDocument::Pdf(opened) = &mut window.tab_mut(target.tab).unwrap().document else {
        unreachable!()
    };
    assert!(opened.session.undo());
    opened.session.select(Selection {
        region: Some(area),
        ..Selection::default()
    });
    let target = window.active().unwrap().target();
    stamps.insert(&mut window, target, 0, 1, L).unwrap();
    let OpenDocument::Pdf(opened) = &window.active().unwrap().document else {
        unreachable!()
    };
    let copied = opened.session.model().pages[0].annotations.last().unwrap();
    assert_eq!(copied.body, Body::Picture(image));
    assert_ne!(copied.author, "author");
    assert_ne!(copied.contents, "private");
    assert!(copied.rect.intersects(&area));
}
