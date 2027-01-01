//! Первая содержательная правка: сдвинуть фигуру, сменить заголовок, запустить показ.

use ro_slides::{
    EMU_PER_POINT, EditError, Frame, HolderKey, Presentation, Selection, Shape, ShapeId, ShapeKind,
    Show, Slide, SlideId, SlidesSession, TextParagraph,
};

const SLIDE: SlideId = SlideId(256);
const TITLE: ShapeId = ShapeId(2);
const BOX: ShapeId = ShapeId(3);

fn presentation() -> Presentation {
    let title = Shape {
        id: TITLE,
        name: "Заголовок".into(),
        holder: Some(HolderKey {
            kind: Some("title".into()),
            index: None,
        }),
        frame: Frame {
            width: 5_000_000,
            height: 900_000,
            ..Frame::default()
        },
        text: Some(vec![TextParagraph::plain("Отчёт за Июнь")]),
        ..Shape::default()
    };
    let figure = Shape {
        id: BOX,
        name: "Итог".into(),
        frame: Frame {
            x: 100 * EMU_PER_POINT,
            y: 200 * EMU_PER_POINT,
            width: 1_000_000,
            height: 500_000,
            ..Frame::default()
        },
        ..Shape::default()
    };
    let picture = Shape {
        id: ShapeId(4),
        name: "Рисунок".into(),
        kind: ShapeKind::Picture,
        frame: figure.frame,
        ..Shape::default()
    };
    Presentation {
        slides: vec![
            Slide {
                id: SLIDE,
                shapes: vec![title, figure, picture],
                ..Slide::default()
            },
            Slide {
                id: SlideId(257),
                hidden: true,
                ..Slide::default()
            },
            Slide {
                id: SlideId(258),
                ..Slide::default()
            },
        ],
        ..Presentation::default()
    }
}

#[test]
fn moves_shape_edits_title_and_shows() {
    let before = presentation();
    let mut session = SlidesSession::new(before.clone());
    session.select(Selection::slide(SLIDE));
    let edit = session
        .model()
        .move_shape(SLIDE, BOX, 20 * EMU_PER_POINT, 0)
        .unwrap();
    session.commit(edit).unwrap();
    let edit = session.model().set_title(SLIDE, "Отчёт за Июль").unwrap();
    session.commit(edit).unwrap();

    let show = Show::from_beginning(session.model()).unwrap();
    let slide = show.slide(session.model()).unwrap();
    assert_eq!(slide.title(), "Отчёт за Июль");
    assert_eq!(slide.shape(BOX).unwrap().frame.x, 120 * EMU_PER_POINT);
    let layers: Vec<_> = slide.shapes.iter().map(|shape| shape.id).collect();
    assert_eq!(layers, [TITLE, BOX, ShapeId(4)]);

    assert!(session.undo());
    assert_eq!(session.model().slides[0].title(), "Отчёт за Июнь");
    assert!(session.undo());
    assert_eq!(session.model(), &before);
    assert_eq!(*session.selection(), Selection::slide(SLIDE));
}

#[test]
fn show_skips_hidden_slides() {
    let model = presentation();
    let mut show = Show::from_beginning(&model).unwrap();
    assert!(show.advance(&model));
    assert_eq!(show.index(), 2);
    assert!(!show.advance(&model), "конец показа");
    assert!(show.back(&model));
    assert_eq!(show.index(), 0);
    assert!(Show::from_beginning(&Presentation::default()).is_none());
}

#[test]
fn text_splits_joins_and_keeps_run_style() {
    let mut session = SlidesSession::new(presentation());
    let at = "Отчёт".len();
    let edit = session
        .model()
        .replace_text((SLIDE, TITLE), 0, at..at + 1, "\n")
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().slides[0].title(), "Отчёт\nза Июнь");
    let edit = session
        .model()
        .delete_backward(session.selection())
        .unwrap();
    session.commit(edit).unwrap();
    assert_eq!(session.model().slides[0].title(), "Отчётза Июнь");
    session.undo();
    session.undo();
    assert_eq!(session.model().slides[0].title(), "Отчёт за Июнь");
}

#[test]
fn rejects_bad_targets() {
    let model = presentation();
    assert!(matches!(
        model.replace_text((SLIDE, BOX), 0, 0..0, "x"),
        Err(EditError::NoText(_))
    ));
    assert!(matches!(
        model.replace_text((SLIDE, TITLE), 0, 1..2, "x"),
        Err(EditError::InvalidRange { .. })
    ));
    let mut session = SlidesSession::new(model);
    let frame = Frame {
        width: -1,
        ..Frame::default()
    };
    let edit = session.model().set_frame(SLIDE, BOX, frame).unwrap();
    assert_eq!(session.commit(edit), Err(EditError::InvalidFrame));
}

#[test]
fn field_text_is_read_only() {
    use ro_slides::{
        EditError, Presentation, Shape, ShapeId, Slide, SlideId, TextParagraph, TextRun,
    };
    let mut paragraph = TextParagraph::plain("Страница ");
    paragraph.runs.push(TextRun {
        text: "7".into(),
        locked: true,
        ..TextRun::default()
    });
    let presentation = Presentation {
        slides: vec![Slide {
            id: SlideId(1),
            shapes: vec![Shape {
                id: ShapeId(2),
                text: Some(vec![paragraph]),
                ..Shape::default()
            }],
            ..Slide::default()
        }],
        ..Presentation::default()
    };
    let edit =
        |range, text: &str| presentation.replace_text((SlideId(1), ShapeId(2)), 0, range, text);
    let start = "Страница ".len();
    assert!(matches!(
        edit(start..start + 1, ""),
        Err(EditError::Locked(_))
    ));
    for (at, expected) in [(start, "Страница №7"), (start + 1, "Страница 7№")] {
        let mut session = ro_slides::SlidesSession::new(presentation.clone());
        session.commit(edit(at..at, "№").unwrap()).unwrap();
        let shape = session.model().shape(SlideId(1), ShapeId(2)).unwrap();
        assert_eq!(shape.plain_text(), expected);
    }
}

#[test]
fn undo_does_not_replace_a_guests_newer_show_options() {
    let mut host = SlidesSession::new(presentation());
    host.host();
    let mut guest = host.fork(ro_session::Lane::new(1).unwrap()).unwrap();
    let first = ro_slides::ShowOptions {
        loops: true,
        ..Default::default()
    };
    let second = ro_slides::ShowOptions {
        plays_voice: false,
        ..Default::default()
    };
    host.commit(host.model().set_show_options(first).unwrap())
        .unwrap();
    guest
        .commit(guest.model().set_show_options(second).unwrap())
        .unwrap();
    host.accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    for record in host.records_after(guest.seen()).unwrap() {
        guest.receive(record).unwrap();
    }
    host.undo();
    assert_eq!(host.model().show_options, second);
    assert_eq!(guest.model().show_options, second);
}

#[test]
fn removing_two_shapes_and_moving_one_restores_only_the_touched_shape() {
    let mut host = SlidesSession::new(presentation());
    host.host();
    let mut guest = host.fork(ro_session::Lane::new(1).unwrap()).unwrap();
    host.commit(host.model().move_shape(SLIDE, BOX, 150, 500).unwrap())
        .unwrap();
    let moved = host.model().shape(SLIDE, BOX).unwrap().frame;
    guest
        .commit(guest.model().remove_shapes(SLIDE, &[TITLE, BOX]).unwrap())
        .unwrap();
    let arrival = host
        .accept(guest.lane(), guest.next_batch().unwrap())
        .unwrap();
    assert_eq!(arrival.clashes.len(), 1);
    let id = arrival.clashes[0].replacement.unwrap();
    assert!(host.restore_replacement(id));
    for record in host.records_after(guest.seen()).unwrap() {
        guest.receive(record).unwrap();
    }
    for copy in [&host, &guest] {
        assert_eq!(copy.model().shape(SLIDE, BOX).unwrap().frame, moved);
        assert!(copy.model().shape(SLIDE, TITLE).is_err());
        assert_eq!(copy.model().slides[0].shapes[0].id, BOX);
    }
    assert!(host.undo());
    assert!(host.model().shape(SLIDE, BOX).is_err());
}
