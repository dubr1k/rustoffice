//! Первая содержательная правка: пометка на странице со сканом и выбор области.

use ro_pdf::{
    AnnotationKind, Document, EditError, OcrLayer, OcrWord, Page, PageSource, PageView, PdfSession,
    Point, Rect, Selection, TextFragment,
};

fn document() -> Document {
    Document {
        pages: vec![Page {
            width: 595.0,
            height: 842.0,
            text: vec![TextFragment {
                text: "Накладная".into(),
                rect: Rect::new(50.0, 40.0, 120.0, 14.0),
            }],
            images: vec![Rect::new(50.0, 100.0, 400.0, 300.0)],
            source: PageSource::File(0),
            ..Page::default()
        }],
        ..Document::default()
    }
}

fn layer(region: Rect) -> OcrLayer {
    OcrLayer {
        region,
        language: "rus".into(),
        words: vec![
            OcrWord {
                text: "Количество".into(),
                rect: Rect::new(60.0, 120.0, 80.0, 12.0),
                confidence: 96.0,
                corrected: false,
                line: 0,
            },
            OcrWord {
                text: "З".into(),
                rect: Rect::new(150.0, 120.0, 8.0, 12.0),
                confidence: 41.0,
                corrected: false,
                line: 0,
            },
        ],
        turns: 0,
    }
}

#[test]
fn annotation_is_bound_to_page() {
    let before = document();
    let mut session = PdfSession::new(before.clone());
    let region = Rect::new(60.0, 110.0, 100.0, 40.0);
    session.select(Selection {
        page: 0,
        region: Some(region),
        ..Selection::default()
    });
    let edit = session
        .model()
        .annotate(0, AnnotationKind::Highlight, region, "Проверить", "Автор")
        .unwrap();
    session.commit(edit).unwrap();
    let annotation = session.model().pages[0].annotations[0].clone();
    for scale in [0.5, 1.0, 2.5] {
        let view = PageView {
            scale,
            origin: Point { x: 10.0, y: 20.0 },
        };
        let screen = view.to_screen(annotation.rect);
        let back = view.to_page(Point {
            x: screen.x,
            y: screen.y,
        });
        assert!((back.x - region.x).abs() < 0.01 && (back.y - region.y).abs() < 0.01);
        assert!((screen.width - region.width * scale).abs() < 0.01);
    }
    assert_eq!(session.model().pages[0].images, before.pages[0].images);
    assert!(session.undo());
    assert_eq!(session.model(), &before);
    assert_eq!(session.selection().region, Some(region));
}

#[test]
fn ocr_does_not_duplicate_text() {
    let mut session = PdfSession::new(document());
    let over_text = Rect::new(40.0, 30.0, 200.0, 40.0);
    assert_eq!(
        session.model().ocr_region(0, over_text),
        Err(EditError::AlreadyHasText)
    );
    let region = session
        .model()
        .ocr_region(0, Rect::new(50.0, 100.0, 4000.0, 60.0))
        .unwrap();
    assert_eq!(region.right(), 595.0, "область обрезана по странице");
    let edit = session.model().accept_ocr(0, layer(region)).unwrap();
    session.commit(edit.clone()).unwrap();
    assert_eq!(session.commit(edit), Err(EditError::AlreadyHasText));
    assert!(session.model().pages[0].ocr[0].words[1].is_doubtful());
    let edit = session.model().correct_word(0, 0, 1, "3").unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().pages[0].ocr[0].text(), "Количество 3");
    assert!(!session.model().pages[0].ocr[0].words[1].is_doubtful());
    session.undo();
    session.undo();
    assert!(session.model().pages[0].ocr.is_empty());
}

#[test]
fn read_only_file_rejects_edits() {
    let mut model = document();
    model.read_only = Some(ro_i18n::Phrase::new("нужен пароль", "password required"));
    let mut session = PdfSession::new(model);
    let edit = session
        .model()
        .annotate(
            0,
            AnnotationKind::Note,
            Rect::new(1.0, 1.0, 20.0, 20.0),
            "",
            "",
        )
        .unwrap();
    assert!(matches!(session.commit(edit), Err(EditError::ReadOnly(_))));
    assert_eq!(
        session.model().region(0, Rect::new(900.0, 1.0, 5.0, 5.0)),
        Err(EditError::InvalidRegion)
    );
}

#[test]
fn undo_does_not_replace_a_guests_newer_ocr_correction() {
    let mut doc = document();
    doc.pages[0]
        .ocr
        .push(layer(Rect::new(50.0, 100.0, 400.0, 60.0)));
    let mut host = PdfSession::new(doc);
    host.host();
    let mut guest = host.fork(ro_session::Lane::new(1).unwrap()).unwrap();
    host.commit(host.model().correct_word(0, 0, 1, "3").unwrap())
        .unwrap();
    guest
        .commit(guest.model().correct_word(0, 0, 1, "8").unwrap())
        .unwrap();
    host.accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    for record in host.records_after(guest.seen()).unwrap() {
        guest.receive(record).unwrap();
    }
    host.undo();
    assert_eq!(host.model().pages[0].ocr[0].text(), "Количество 8");
    assert_eq!(guest.model().pages[0].ocr[0].text(), "Количество 8");
}

#[test]
fn invalid_ocr_corrections_are_refused_before_saving() {
    let mut doc = document();
    doc.pages[0]
        .ocr
        .push(layer(Rect::new(50., 100., 400., 60.)));
    for bad in ["", "  ", "с\0чет", "один\nдва", "а\tб"] {
        assert!(doc.correct_word(0, 0, 1, bad).is_err(), "{bad:?}");
    }
    assert!(doc.correct_word(0, 0, 1, "счёт").is_ok());
}

#[test]
fn reject_ocr_layers_with_irrecoverable_geometry_or_confidence() {
    let mut session = PdfSession::new(document());
    let region = Rect::new(50., 100., 400., 60.);
    let known = layer(region);
    for bad in [0., -1., f32::NAN] {
        let mut wrong = known.clone();
        wrong.words[0].rect.width = bad;
        let edit = session.model().accept_ocr(0, wrong).unwrap();
        assert!(session.commit(edit).is_err());
    }
    for bad in [-1., 101., f32::NAN] {
        let mut wrong = known.clone();
        wrong.words[1].confidence = bad;
        let edit = session.model().accept_ocr(0, wrong).unwrap();
        assert!(session.commit(edit).is_err());
    }
    let mut wrong = known.clone();
    wrong.words[0].text = "А\0Б".into();
    let edit = session.model().accept_ocr(0, wrong).unwrap();
    assert!(session.commit(edit).is_err());
    assert!(session.model().pages[0].ocr.is_empty());
    assert_eq!(session.undo_depth(), 0);
    session
        .commit(session.model().accept_ocr(0, known).unwrap())
        .unwrap();
    assert!(session.undo());
    assert_eq!(session.model(), &document());
}

#[test]
fn deleting_a_layer_reports_a_simultaneous_word_correction() {
    use ro_pdf::{Operation, PdfTransaction};
    use ro_session::{Lane, Loss};
    let mut doc = document();
    doc.pages[0]
        .ocr
        .push(layer(Rect::new(50.0, 100.0, 400.0, 60.0)));
    let mut host = PdfSession::new(doc);
    host.host();
    let mut guest = host.fork(Lane::new(1).unwrap()).unwrap();
    host.commit(host.model().correct_word(0, 0, 1, "7").unwrap())
        .unwrap();
    guest
        .commit(PdfTransaction::single(
            ro_i18n::Phrase::new("Удаление слоя", "Remove layer"),
            Operation::RemoveOcr { page: 0, index: 0 },
        ))
        .unwrap();
    let arrival = host
        .accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    assert_eq!(arrival.clashes.len(), 1);
    assert_eq!(arrival.clashes[0].loss, Loss::Replaced);
    for record in host.records_after(guest.seen()).unwrap() {
        guest.receive(record).unwrap();
    }
    assert!(host.model().pages[0].ocr.is_empty());
    assert!(guest.undo());
    host.accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    assert_eq!(host.model().pages[0].ocr[0].text(), "Количество 7");
}
