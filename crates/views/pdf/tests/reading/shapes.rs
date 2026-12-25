//! Фигуры в PDF используют обычные штрихи пера.

use super::sample;
use ro_codecs::Limits;
use ro_i18n::Phrase;
use ro_pdf::{AnnotationKind, Caption, PdfSession, Rect, Selection};
use ro_pdf_format::PdfFile;
use ro_pdf_view::shapes::{Area, Direction, Figure, Unavailable};
use ro_pdf_view::{PdfView, Pen};

fn select(session: &mut PdfSession, region: Rect) {
    session.select(Selection {
        region: Some(region),
        ..Selection::default()
    });
}

#[test]
fn directional_strokes_and_closed_oval_fit_in_the_region() {
    let (_, doc) = PdfFile::open(sample(), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    let pen = Pen::default();
    for region in [
        Rect::new(1., 10., 140., 90.),
        Rect::new(25., 40., 18., 310.),
        Rect::new(5., 300., 270., 16.),
    ] {
        select(&mut session, region);
        let area = Area::selected(&session).unwrap();
        let oval = area.draw(&pen, Figure::Oval, Direction::Right).unwrap();
        let looped = &oval.ink.strokes[0];
        assert!(looped.len() > 20);
        assert_eq!(looped.first(), looped.last());
        for (dir, dx, dy) in [
            (Direction::Right, 1, 0),
            (Direction::UpRight, 1, -1),
            (Direction::Up, 0, -1),
            (Direction::UpLeft, -1, -1),
            (Direction::Left, -1, 0),
            (Direction::DownLeft, -1, 1),
            (Direction::Down, 0, 1),
            (Direction::DownRight, 1, 1),
        ] {
            for figure in [Figure::Line, Figure::Arrow] {
                let drawing = area.draw(&pen, figure, dir).unwrap();
                let strokes = &drawing.ink.strokes;
                let [a, b] = [strokes[0][0], strokes[0][1]];
                let sign = |v: f32| {
                    if v.abs() < 0.001 {
                        0
                    } else if v > 0. {
                        1
                    } else {
                        -1
                    }
                };
                assert_eq!((sign(b.x - a.x), sign(b.y - a.y)), (dx, dy));
                if figure == Figure::Arrow {
                    assert_eq!(strokes.len(), 3);
                    assert_eq!((strokes[1][0], strokes[2][0]), (b, b));
                } else {
                    assert_eq!(strokes.len(), 1);
                }
                let bounds = drawing.ink.bounds().unwrap();
                assert!(bounds.x >= region.x && bounds.y >= region.y);
                assert!(bounds.right() <= region.right() && bounds.bottom() <= region.bottom());
            }
        }
    }
}

#[test]
fn each_figure_undoes_separately_and_reopens_as_ink() {
    let (file, doc) = PdfFile::open(sample(), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    let mut view = PdfView::default();
    view.toggle_pen();
    view.shape_pen().color = [117, 38, 95];
    view.toggle_pen();
    view.shape_pen().width = 3.;
    let shapes = [Figure::Oval, Figure::Arrow, Figure::Line];
    let mut areas = Vec::new();
    for (index, shape) in shapes.into_iter().enumerate() {
        select(
            &mut session,
            Rect::new(20., 95. + 50. * index as f32, 180., 40.),
        );
        let area = Area::selected(&session).unwrap();
        let line = area
            .draw(view.shape_pen(), shape, Direction::DownRight)
            .unwrap();
        assert_eq!(line.color, [117, 38, 95]);
        assert_eq!(line.ink.width, 3.);
        assert!(!line.is_more);
        areas.push(line.ink.bounds().unwrap());
        let edit = session
            .model()
            .draw(line.page, line.ink, line.color, Caption::default())
            .unwrap();
        session.commit(edit).unwrap();
    }
    assert!(session.undo());
    assert_eq!(session.model().pages[0].annotations.len(), 3);
    assert!(session.redo());
    let saved = file.write(session.model()).unwrap();
    assert_eq!(saved.windows(8).filter(|s| *s == b"/InkList").count(), 3);
    let (_, reopened) = PdfFile::open(saved, Limits::default()).unwrap();
    let page = &reopened.pages[0];
    assert_eq!(page.annotations.len(), 4);
    assert_eq!(page.annotations[0].contents, "old");
    for (mark, expected) in page.annotations[1..].iter().zip(areas) {
        assert_eq!(mark.kind, AnnotationKind::Ink);
        assert_eq!(mark.color, [117, 38, 95]);
        assert!(mark.contents.is_empty());
        assert!((mark.rect.x - expected.x).abs() < 0.02);
        assert!((mark.rect.y - expected.y).abs() < 0.02);
        assert!((mark.rect.width - expected.width).abs() < 0.02);
        assert!((mark.rect.height - expected.height).abs() < 0.02);
    }
}

#[test]
fn protects_marked_areas_and_rejects_tiny_or_read_only_targets() {
    let (_, doc) = PdfFile::open(sample(), Limits::default()).unwrap();
    let mut session = PdfSession::new(doc);
    let target = Rect::new(10., 10., 120., 40.);
    let edit = session
        .model()
        .annotate(
            0,
            AnnotationKind::Redaction,
            Rect::new(100., 40., 50., 50.),
            "",
            "",
        )
        .unwrap();
    session.commit(edit).unwrap();
    select(&mut session, target);
    assert_eq!(
        Area::selected(&session).unwrap_err(),
        Unavailable::Protected
    );
    assert!(session.undo());
    select(&mut session, target);
    assert!(Area::selected(&session).is_ok());
    select(&mut session, Rect::new(1., 1., 2., 2.));
    let area = Area::selected(&session).unwrap();
    for shape in [Figure::Oval, Figure::Line, Figure::Arrow] {
        assert!(
            area.draw(&Pen::default(), shape, Direction::Right)
                .is_none()
        );
    }
    let mut doc = session.model().clone();
    doc.read_only = Some(Phrase::new("Только чтение", "Read only"));
    let mut session = PdfSession::new(doc);
    select(&mut session, target);
    assert_eq!(
        Area::selected(&session).unwrap_err(),
        Unavailable::NoSelection
    );
}
