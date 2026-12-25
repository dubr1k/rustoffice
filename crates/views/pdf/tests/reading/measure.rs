//! Измерения временные. В историю попадает только явное нанесение размера на лист.

use super::Desk;
use egui::{Key, Modifiers};
use ro_pdf_view::{MeasureTool, MeasureUnit};
use ro_stage::{click, key};

fn point(desk: &mut Desk, x: f32, y: f32) {
    let (x, y) = Desk::at(x, y);
    desk.send(click(x, y));
}

#[test]
fn distance_survives_zoom_and_escape_changes_no_content() {
    let mut desk = Desk::new();
    let before = desk.session.revision();
    desk.view.measurement.select(Some(MeasureTool::Distance));
    point(&mut desk, 30., 30.);
    point(&mut desk, 102., 30.);
    let length = desk.view.measurement.distance().unwrap();
    assert!((length - 25.4).abs() < 0.001);
    for zoom in [0.875, 1.375, 1.] {
        desk.stage.frame(Vec::new(), |ui| {
            desk.view
                .show(ui, &desk.kit, &mut desk.session, zoom, &desk.source);
        });
        assert_eq!(desk.view.measurement.distance(), Some(length));
    }
    desk.send(key(Key::Escape, Modifiers::NONE));
    assert!(desk.view.measurement.tool().is_none());
    assert_eq!(desk.view.measurement.count(), 0);
    assert_eq!(desk.session.revision(), before);
    assert!(!desk.session.is_dirty());
}

#[test]
fn only_valid_calibration_applies_and_contour_uses_it_twice() {
    let mut desk = Desk::new();
    desk.view.measurement.select(Some(MeasureTool::Calibrate));
    point(&mut desk, 30., 30.);
    point(&mut desk, 30., 30.);
    assert_eq!(desk.view.measurement.count(), 1);
    point(&mut desk, 90., 30.);
    let ruler = &mut desk.view.measurement;
    for invalid in ["NaN", "inf", "0", "-3", "1,2.4", "1e300"] {
        ruler.reference = invalid.into();
        assert!(!ruler.can_calibrate());
        ruler.calibrate();
        assert_eq!(ruler.ratio(), 1.);
    }
    ruler.reference = "12,0".into();
    ruler.calibrate();
    assert_eq!(ruler.count(), 0);
    ruler.select(Some(MeasureTool::Contour));
    for (x, y) in [(30., 30.), (90., 30.), (90., 110.)] {
        point(&mut desk, x, y);
    }
    let ruler = &mut desk.view.measurement;
    let (perimeter, area) = ruler.contour().unwrap();
    assert!((perimeter - 48.).abs() < 0.001);
    assert!((area.unwrap() - 96.).abs() < 0.001);
    ruler.unit = MeasureUnit::Centimeter;
    let (perimeter, area) = ruler.contour().unwrap();
    assert!((perimeter - 4.8).abs() < 0.001);
    assert!((area.unwrap() - 0.96).abs() < 0.001);
    ruler.remove_point();
    assert!(ruler.contour().is_none());
    ruler.reset();
    assert_eq!(ruler.ratio(), 1.);
    assert_eq!(ruler.count(), 0);
    assert!(!desk.session.is_dirty());
}

#[test]
fn rotating_keeps_the_segment_but_another_page_starts_fresh() {
    let mut desk = Desk::new();
    desk.view.measurement.select(Some(MeasureTool::Calibrate));
    point(&mut desk, 40., 40.);
    point(&mut desk, 100., 120.);
    desk.view.measurement.reference = "200".into();
    desk.view.measurement.calibrate();
    point(&mut desk, 40., 40.);
    point(&mut desk, 100., 120.);
    let edit = desk.session.model().turn_pages(0..1, 1).unwrap();
    desk.session.commit(edit).unwrap();
    desk.send(Vec::new());
    assert!((desk.view.measurement.distance().unwrap() - 200.).abs() < 0.001);
    desk.send(key(Key::End, Modifiers::NONE));
    desk.send(Vec::new());
    assert_eq!(desk.view.measurement.count(), 0);
    assert_eq!(desk.view.measurement.ratio(), 1.);
}

#[test]
fn crossed_sides_do_not_report_a_misleading_area() {
    let mut desk = Desk::new();
    desk.view.measurement.select(Some(MeasureTool::Contour));
    for (x, y) in [(30., 30.), (90., 100.), (50., 110.), (100., 40.)] {
        point(&mut desk, x, y);
    }
    let (perimeter, area) = desk.view.measurement.contour().unwrap();
    assert!(perimeter > 0.);
    assert!(area.is_none());
    let page = &desk.session.model().pages[0];
    assert!(
        desk.view
            .measurement
            .dimension(0, page, "10".into())
            .is_err()
    );
}

#[test]
fn calibrated_dimension_is_one_undo_step_and_survives_saving() {
    use ro_pdf::{AnnotationKind, Body};
    let mut desk = Desk::new();
    desk.view.measurement.select(Some(MeasureTool::Calibrate));
    point(&mut desk, 30., 30.);
    point(&mut desk, 90., 30.);
    let page = &desk.session.model().pages[0];
    assert!(
        desk.view
            .measurement
            .dimension(0, page, "10".into())
            .is_err()
    );
    desk.view.measurement.reference = "12,5".into();
    desk.view.measurement.calibrate();
    point(&mut desk, 45., 80.);
    point(&mut desk, 165., 80.);
    let ruler = &desk.view.measurement;
    let length = ruler.distance().unwrap();
    assert!((length - 25.0).abs() < 0.001);
    let label = format!("{length:.0} мм");
    let page = &desk.session.model().pages[0];
    let dimension = ruler.dimension(0, page, label.clone()).unwrap();
    let before = page.annotations.clone();
    let tx = desk
        .session
        .model()
        .add_dimension(0, &dimension, "RustOffice")
        .unwrap();
    assert_eq!(tx.operations.len(), 2);
    desk.session.commit(tx).unwrap();
    let marks = &desk.session.model().pages[0].annotations;
    assert_eq!(marks.len(), before.len() + 2);
    let pair = &marks[before.len()..];
    assert_ne!(pair[0].id, pair[1].id);
    assert_eq!(pair[0].kind, AnnotationKind::Ink);
    assert_eq!(pair[1].kind, AnnotationKind::TextBox);
    assert_eq!(pair[1].contents, label);
    assert!(!pair[0].rect.intersects(&pair[1].rect));
    assert!(desk.session.undo());
    assert_eq!(desk.session.model().pages[0].annotations, before);
    assert!(desk.session.redo());
    let (file, _) = super::PdfFile::open(super::sample(), super::Limits::default()).unwrap();
    let bytes = file.write(desk.session.model()).unwrap();
    let (_, saved) = super::PdfFile::open(bytes, super::Limits::default()).unwrap();
    let marks = &saved.pages[0].annotations;
    assert_eq!(marks.len(), before.len() + 2);
    assert!(matches!(marks[before.len()].body, Body::Ink(_)));
    assert_eq!(marks[before.len() + 1].contents, label);
    assert!(matches!(marks[before.len() + 1].body, Body::Text(_)));
    desk.view.measurement.clear();
    assert!((desk.view.measurement.ratio() - 12.5 / 60.0 / (25.4 / 72.0)).abs() < 0.001);
}

#[test]
fn contour_uses_straight_sides_on_the_rotated_page() {
    use ro_pdf::Body;
    let mut desk = Desk::new();
    desk.view.measurement.select(Some(MeasureTool::Contour));
    for (x, y) in [(30., 30.), (90., 30.), (90., 110.)] {
        point(&mut desk, x, y);
    }
    let ruler = &desk.view.measurement;
    let label = "P = 84.667 mm, A = 298.685 mm²";
    let original = ruler
        .dimension(0, &desk.session.model().pages[0], label.into())
        .unwrap();
    let edit = desk.session.model().turn_pages(0..1, 1).unwrap();
    desk.session.commit(edit).unwrap();
    let doc = desk.session.model();
    assert!(doc.add_dimension(0, &original, "").is_err());
    assert!(ruler.dimension(1, &doc.pages[1], label.into()).is_err());
    let dimension = ruler.dimension(0, &doc.pages[0], label.into()).unwrap();
    let tx = doc.add_dimension(0, &dimension, "").unwrap();
    desk.session.commit(tx).unwrap();
    let page = &desk.session.model().pages[0];
    let Body::Ink(ink) = &page.annotations[1].body else {
        panic!("нет контура")
    };
    assert_eq!(ink.strokes.len(), 3);
    assert!(ink.strokes.iter().all(|side| side.len() == 2));
    assert_eq!(ink.strokes[2][1], ink.strokes[0][0]);
    assert!((ink.strokes[0][0].x - 370.).abs() < 0.01);
    assert!((ink.strokes[0][0].y - 30.).abs() < 0.01);
    assert_eq!(page.annotations[2].contents, label);
}

#[test]
fn a_dimension_never_moves_endpoints_or_clips_its_text() {
    use ro_pdf::{Dimension, EditError, Page, Point};
    let page = Page::blank(120., 75.);
    let pair = |x| [Point { x, y: 5. }, Point { x: 100., y: 5. }];
    for x in [0., 1., -1., 130., f32::NAN] {
        assert_eq!(
            Dimension::new(&page, &pair(x), "5 cm".into()),
            Err(EditError::InvalidRegion)
        );
    }
    assert_eq!(
        Dimension::new(&page, &pair(5.), "12345".repeat(12)),
        Err(EditError::TextTooLong)
    );
    // Над отрезком места нет, подпись должна поместиться под ним.
    assert!(Dimension::new(&page, &pair(5.), "5 cm".into()).is_ok());
}
