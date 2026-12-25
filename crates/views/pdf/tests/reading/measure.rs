//! Измерения относятся к виду страницы и не участвуют в истории документа.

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
}
