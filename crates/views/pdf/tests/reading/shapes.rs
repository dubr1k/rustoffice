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

/// Ставим вершины теми же щелчками, что и при работе с чертежом.
fn vertices(points: &[(f32, f32)]) -> super::Desk {
    let mut desk = super::Desk::new();
    desk.view
        .measurement
        .select(Some(ro_pdf_view::MeasureTool::Polygon));
    for &(x, y) in points {
        let (x, y) = super::Desk::at(x, y);
        desk.send(ro_stage::click(x, y));
    }
    desk
}

#[test]
fn polygon_closes_with_straight_sides_and_reopens_as_one_drawing() {
    let mut desk = vertices(&[(45., 45.), (165., 45.), (195., 150.), (75., 180.)]);
    assert!(!desk.session.is_dirty());
    let pen = desk.view.shape_pen();
    pen.color = [30, 110, 211];
    pen.width = 3.5;
    let (color, width) = (pen.color, pen.width);
    let line = desk
        .view
        .measurement
        .polygon(&desk.session, color, width, 57)
        .unwrap();
    assert_eq!(line.page, 0);
    assert!(!line.is_more);
    let strokes = &line.ink.strokes;
    assert_eq!(strokes.len(), 4);
    for (i, side) in strokes.iter().enumerate() {
        assert_eq!(side.len(), 2);
        assert_eq!(side[1], strokes[(i + 1) % strokes.len()][0]);
    }
    let edit = desk
        .session
        .model()
        .draw(line.page, line.ink, line.color, Caption::default())
        .unwrap();
    desk.session.commit(edit).unwrap();
    assert_eq!(desk.session.model().pages[0].annotations.len(), 2);
    assert!(desk.session.undo());
    assert_eq!(desk.session.model().pages[0].annotations.len(), 1);
    assert!(desk.session.redo());
    let (file, _) = PdfFile::open(sample(), Limits::default()).unwrap();
    let bytes = file.write(desk.session.model()).unwrap();
    let (_, saved) = PdfFile::open(bytes, Limits::default()).unwrap();
    let marks = &saved.pages[0].annotations;
    assert_eq!(marks.len(), 2);
    assert_eq!(marks[1].color, color);
    assert!(marks[1].contents.is_empty());
    let ro_pdf::Body::Ink(ink) = &marks[1].body else {
        panic!("нет рисунка")
    };
    assert_eq!(ink.width, width);
    assert_eq!(ink.opacity, 57);
    assert_eq!(ink.strokes.len(), 4);
}

#[test]
fn polygon_rejects_crossings_clipping_and_protected_content() {
    let mut desk = vertices(&[(30., 30.), (90., 100.), (50., 110.), (100., 40.)]);
    let draw = |desk: &super::Desk| {
        desk.view
            .measurement
            .polygon(&desk.session, [12, 72, 182], 4., 100)
    };
    assert_eq!(draw(&desk), Err(Unavailable::NoSelection));
    desk.view.measurement.remove_point();
    assert!(draw(&desk).is_ok());
    let edit = desk
        .session
        .model()
        .annotate(
            0,
            AnnotationKind::Redaction,
            Rect::new(30., 30., 30., 30.),
            "",
            "",
        )
        .unwrap();
    desk.session.commit(edit).unwrap();
    assert_eq!(draw(&desk), Err(Unavailable::Protected));
    let mut edge = vertices(&[(1., 30.), (90., 100.), (50., 110.)]);
    assert_eq!(draw(&edge), Err(Unavailable::NoSelection));
    edge.send(ro_stage::key(egui::Key::Escape, egui::Modifiers::NONE));
    assert!(edge.view.measurement.tool().is_none());
    assert!(!edge.session.is_dirty());
}
