//! Выбор растров страницы мышью поверх фона, за текстом и пометками.

use egui::{Event, Key, Modifiers, PointerButton};
use ro_pdf::{FieldId, Link, LinkTarget, Part, PdfSession, Rect, Widget};
use ro_stage::{click, drag, key, press, release};

use super::Desk;

fn layered() -> Desk {
    let mut desk = Desk::new();
    let mut model = desk.session.model().clone();
    let page = &mut model.pages[0];
    page.images = vec![page.bounds(), Rect::new(30., 120., 80., 40.)];
    page.links.push(Link {
        origin: None,
        rect: Rect::new(20., 80., 60., 20.),
        target: Some(LinkTarget::Blocked),
        is_named: false,
    });
    page.widgets.push(Widget {
        field: FieldId(1),
        state: None,
        rect: Rect::new(110., 80., 60., 20.),
        turns: 0,
        is_shown: true,
        origin: None,
    });
    desk.session = PdfSession::new(model);
    desk.send(Vec::new());
    desk
}

fn right(x: f32, y: f32) -> Vec<Event> {
    let (x, y) = Desk::at(x, y);
    let mut events = click(x, y);
    for event in &mut events {
        if let Event::PointerButton { button, .. } = event {
            *button = PointerButton::Secondary;
        }
    }
    events
}

#[test]
fn picture_can_be_picked_by_either_button_above_the_scan() {
    let mut desk = layered();
    let (x, y) = Desk::at(75., 140.);
    desk.send(click(x, y));
    assert_eq!(desk.session.selection().part, Some(Part::Image(1)));
    desk.send(key(Key::Escape, Modifiers::NONE));
    assert_eq!(desk.session.selection().part, None);
    desk.send(right(75., 140.));
    assert_eq!(desk.session.selection().part, Some(Part::Image(1)));
}

#[test]
fn scans_allow_a_region_even_after_selecting_the_background() {
    let mut desk = layered();
    desk.send(right(180., 210.));
    assert_eq!(desk.session.selection().part, Some(Part::Image(0)));
    desk.pull((120., 190.), (180., 230.));
    let rect = desk.session.selection().region.expect("область скана");
    assert!((rect.width - 60.).abs() < 1.);
    desk.send(right(160., 205.));
    assert_eq!(desk.session.selection().region, Some(rect));
    assert_eq!(desk.session.selection().part, None);
}

#[test]
fn marks_links_fields_and_text_take_priority_over_an_image() {
    let mut desk = layered();
    let line = desk.session.model().pages[0].text[0].rect;
    for (x, y) in [(50., 90.), (140., 90.), (line.x + 1., line.y + 1.)] {
        desk.send(right(x, y));
        assert_eq!(desk.session.selection().part, None);
    }
    desk.send(right(120., 290.));
    assert!(desk.session.selection().annotation.is_some());
    assert_eq!(desk.session.selection().part, None);
}

#[test]
fn selected_picture_can_move_and_resize_while_reading() {
    for (point, expected) in [
        ((70., 140.), Rect::new(50., 130., 80., 40.)),
        ((110., 160.), Rect::new(30., 120., 100., 50.)),
    ] {
        let mut desk = layered();
        desk.send(right(70., 140.));
        let (x, y) = Desk::at(point.0, point.1);
        let (to_x, to_y) = Desk::at(point.0 + 20., point.1 + 10.);
        desk.send(press(x, y));
        desk.send(drag(to_x, to_y));
        let mut placed = None;
        desk.stage.frame(release(to_x, to_y), |ui| {
            let shown = desk
                .view
                .show(ui, &desk.kit, &mut desk.session, 1., &desk.source);
            placed = shown.placed.or(placed);
        });
        let actual = placed.expect("новая рамка рисунка").rect;
        assert!((actual.x - expected.x).abs() < 0.1);
        assert!((actual.y - expected.y).abs() < 0.1);
        assert!((actual.width - expected.width).abs() < 0.1);
        assert!((actual.height - expected.height).abs() < 0.1);
    }
}

#[test]
fn picture_selection_yields_to_pen_and_ocr_review() {
    let mut desk = layered();
    desk.send(right(70., 140.));
    desk.view.toggle_pen();
    desk.send(Vec::new());
    assert!(desk.session.selection().part.is_none());
    desk.view.toggle_pen();
    desk.send(right(70., 140.));
    assert_eq!(desk.session.selection().part, Some(Part::Image(1)));
    desk.view.review = Some(ro_pdf_view::Review {
        page: 0,
        layer: ro_pdf::OcrLayer::default(),
        word: None,
    });
    let (x, y) = Desk::at(75., 140.);
    desk.send(click(x, y));
    assert!(desk.session.selection().part.is_none());
}

#[test]
fn secondary_click_selects_the_link_area_without_following_it() {
    let mut desk = layered();
    desk.stage.frame(right(50., 90.), |ui| {
        let response = desk
            .view
            .show(ui, &desk.kit, &mut desk.session, 1., &desk.source);
        assert!(response.asked.is_none());
    });
    assert_eq!(
        desk.session.selection().region,
        Some(Rect::new(20., 80., 60., 20.))
    );
}
