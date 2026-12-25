//! Ластик работает только по линии, включая отдельную точку и группу штрихов.

use super::{Desk, Limits, PdfFile, PdfSession, click, sample};
use ro_pdf::{AnnotationId, Body, Caption, Ink, Point};

fn point(x: f32, y: f32) -> Point {
    Point { x, y }
}

fn drawing() -> Ink {
    Ink {
        strokes: vec![
            vec![point(45., 100.), point(195., 250.)],
            vec![point(160., 125.)],
        ],
        width: 3.,
        opacity: 100,
    }
}

fn add(session: &mut PdfSession, ink: Ink) -> AnnotationId {
    let tx = session
        .model()
        .draw(0, ink, [20, 90, 145], Caption::default())
        .unwrap();
    session.commit(tx).unwrap();
    session.model().pages[0].annotations.last().unwrap().id
}

fn erase(desk: &mut Desk, x: f32, y: f32) -> Option<(usize, AnnotationId)> {
    let (x, y) = Desk::at(x, y);
    let mut erased = None;
    desk.stage.frame(click(x, y), |ui| {
        let shown = desk
            .view
            .show(ui, &desk.kit, &mut desk.session, 1.0, &desk.source);
        assert!(shown.drawn.is_none());
        erased = shown.erased.or(erased);
    });
    erased
}

#[test]
fn eraser_skips_empty_parts_of_the_frame_and_picks_the_top_drawing() {
    let mut desk = Desk::new();
    let first = add(&mut desk.session, drawing());
    let top = add(&mut desk.session, Ink::stroke(&[point(120., 175.)], 4.));
    desk.view.toggle_pen();
    desk.view.pen.as_mut().unwrap().set_eraser(true);
    desk.send(Vec::new());
    assert_eq!(erase(&mut desk, 120., 120.), None);
    assert_eq!(erase(&mut desk, 120., 290.), None); // Старая пометка Square.
    assert_eq!(erase(&mut desk, 160., 125.), Some((0, first)));
    assert_eq!(erase(&mut desk, 95., 150.), Some((0, first)));
    assert_eq!(erase(&mut desk, 120., 175.), Some((0, top)));
    desk.view.toggle_pen();
    desk.view.toggle_pen();
    assert!(!desk.view.pen.as_ref().unwrap().erasing());
}

#[test]
fn saved_pen_geometry_survives_reopen_and_erase_undo_redo() {
    let (file, doc) = PdfFile::open(sample(), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    add(&mut session, drawing());
    let saved = file.write(session.model()).unwrap();
    let (file, doc) = PdfFile::open(saved, Limits::default()).unwrap();
    let mark = &doc.pages[0].annotations[1];
    let id = mark.id;
    assert!(mark.origin.is_some());
    assert_eq!(mark.body, Body::Ink(drawing()));
    assert!(doc.draw_more(0, id, drawing()).is_err());
    let old = doc.pages[0].annotations[0].clone();
    let mut session = PdfSession::new(doc);
    let tx = session.model().remove_annotation(0, id).unwrap();
    session.commit(tx).unwrap();
    assert!(session.undo());
    assert_eq!(
        session.model().pages[0].annotations[1].body,
        Body::Ink(drawing())
    );
    assert!(session.redo());
    let saved = file.write(session.model()).unwrap();
    let (_, doc) = PdfFile::open(saved, Limits::default()).unwrap();
    assert_eq!(doc.pages[0].annotations, vec![old]);
}

#[test]
fn ink_with_a_foreign_name_keeps_its_appearance_and_has_no_eraser_path() {
    let (file, doc) = PdfFile::open(sample(), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    add(&mut session, drawing());
    let mut saved = file.write(session.model()).unwrap();
    // В имени NM меняем первый символ, не сдвигая объекты в PDF.
    let prefix = b"FEFF0052007500730074004F0066006600690063006500200069006E006B0020";
    let at = saved
        .windows(prefix.len())
        .position(|s| s == prefix)
        .unwrap();
    saved[at + 7] = b'3';
    let (file, doc) = PdfFile::open(saved.clone(), Limits::default()).unwrap();
    let mark = &doc.pages[0].annotations[1];
    assert_eq!(mark.kind, ro_pdf::AnnotationKind::Ink);
    assert_eq!(mark.body, Body::Plain);
    assert_eq!(file.write(&doc).unwrap(), saved);
}
