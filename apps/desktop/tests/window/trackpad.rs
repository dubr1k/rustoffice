//! На Mac ⌘ для сохранения можно нажать ещё до окончания прокрутки.

use egui::{Event, Key, Modifiers, MouseWheelSource, MouseWheelUnit, TouchPhase};
use ro_documents::DocumentKind;
use ro_stage::{key, text};

use crate::desk::{COMMAND, Desk, file, folder};

fn scroll(source: MouseWheelSource, phase: TouchPhase, modifiers: Modifiers) -> Event {
    Event::MouseWheel {
        unit: MouseWheelUnit::Point,
        delta: egui::vec2(0.0, 12.0),
        phase,
        source,
        modifiers,
    }
}

fn zoom(desk: &Desk) -> f32 {
    desk.app.window().active().unwrap().zoom()
}

#[test]
fn save_during_trackpad_motion_keeps_document_zoom() {
    let root = folder("trackpad-save");
    let path = file(&root, DocumentKind::Writer, "a.docx");
    let before = std::fs::read(&path).unwrap();
    let mut desk = Desk::new(&root, vec![path.clone()]);
    desk.send(text("50"));
    assert!(desk.document().is_dirty());
    let initial = zoom(&desk);
    let cmd = COMMAND | Modifiers::MAC_CMD;
    let trackpad = MouseWheelSource::Trackpad;
    let momentum = MouseWheelSource::Momentum;
    desk.send(vec![
        Event::PointerMoved(egui::pos2(600.0, 400.0)),
        scroll(trackpad, TouchPhase::Start, Modifiers::NONE),
        scroll(trackpad, TouchPhase::Move, Modifiers::NONE),
    ]);
    // ⌘ уже нажата, а S придёт только в следующем кадре.
    desk.send(vec![scroll(trackpad, TouchPhase::Move, cmd)]);
    assert_eq!(zoom(&desk), initial);
    let mut events = vec![
        scroll(trackpad, TouchPhase::End, cmd),
        scroll(momentum, TouchPhase::Start, cmd),
        scroll(momentum, TouchPhase::Move, cmd),
    ];
    events.extend(key(Key::S, cmd));
    desk.send(events);
    desk.send(vec![scroll(momentum, TouchPhase::Move, cmd)]);
    super::fields::saved(&mut desk, &path, &before);
    assert_eq!(zoom(&desk), initial);
}

#[test]
fn pinch_and_command_held_before_scroll_still_zoom() {
    let root = folder("trackpad-zoom");
    let path = file(&root, DocumentKind::Writer, "a.docx");
    let mut desk = Desk::new(&root, vec![path]);
    let initial = zoom(&desk);
    desk.send(vec![
        Event::PointerMoved(egui::pos2(600.0, 400.0)),
        Event::Zoom(1.1),
    ]);
    let pinched = zoom(&desk);
    assert!(pinched > initial);
    let cmd = COMMAND | Modifiers::MAC_CMD;
    let trackpad = MouseWheelSource::Trackpad;
    desk.send(vec![
        scroll(trackpad, TouchPhase::Start, cmd),
        scroll(trackpad, TouchPhase::Move, cmd),
    ]);
    assert!(zoom(&desk) > pinched);
}

#[test]
fn pinch_stops_momentum_but_allows_the_next_scroll() {
    let root = folder("trackpad-pdf-pinch");
    let path = super::fields::copy(&root, "pinch.pdf");
    let mut desk = super::fields::open(&root, vec![path]);
    let page_top = |desk: &Desk| {
        desk.stage
            .pictures()
            .into_iter()
            .find(|(_, rect)| rect.size().min_elem() > 400.)
            .unwrap()
            .1
            .top()
    };
    let momentum = |phase| scroll(MouseWheelSource::Momentum, phase, Modifiers::NONE);
    desk.send(vec![
        Event::PointerMoved(egui::pos2(600., 430.)),
        Event::Zoom(1.5),
    ]);
    let top = page_top(&desk);
    desk.send(vec![
        momentum(TouchPhase::Start),
        momentum(TouchPhase::Move),
    ]);
    desk.send(vec![momentum(TouchPhase::Move)]);
    assert_eq!(page_top(&desk), top);
    desk.send(vec![momentum(TouchPhase::End)]);
    let touch = |phase| scroll(MouseWheelSource::Trackpad, phase, Modifiers::NONE);
    desk.send(vec![touch(TouchPhase::Start), touch(TouchPhase::Move)]);
    assert!(page_top(&desk) > top + 5.);
    assert!(!desk.document().is_dirty());
}

#[test]
fn pinch_does_not_pan_when_trackpad_sends_both_axes_in_one_frame() {
    fn page(name: &str, simultaneous: bool) -> egui::Rect {
        let root = folder(name);
        let path = super::fields::copy(&root, "pinch.pdf");
        let mut desk = super::fields::open(&root, vec![path]);
        let mut events = vec![Event::PointerMoved(egui::pos2(600., 430.)), Event::Zoom(2.)];
        if simultaneous {
            events.push(Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: egui::vec2(-24., -30.),
                phase: TouchPhase::Move,
                source: MouseWheelSource::Trackpad,
                modifiers: Modifiers::NONE,
            });
        }
        desk.send(events);
        desk.send(vec![]);
        desk.stage
            .pictures()
            .into_iter()
            .find(|(_, r)| r.size().min_elem() > 400.)
            .unwrap()
            .1
    }
    assert_eq!(page("pinch-alone", false), page("pinch-mixed", true));
}
