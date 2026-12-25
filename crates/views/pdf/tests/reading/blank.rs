//! Бланки без полей и приоритет полей поверх скана.

use super::Desk;
use egui::{Event, Key, Modifiers};
use ro_pdf::{AnnotationKind, Caption, FieldId, Part, PdfSession, Rect, Widget};
use ro_pdf_view::{BlankTool, PdfShown};
use ro_stage::{click, key};

fn frame(desk: &mut Desk, events: Vec<Event>) -> PdfShown {
    let mut result = None;
    desk.stage.frame(events, |ui| {
        result = Some(
            desk.view
                .show(ui, &desk.kit, &mut desk.session, 1., &desk.source),
        );
    });
    result.unwrap()
}

#[test]
fn stamps_over_scan_undo_separately_and_leave_real_fields_alone() {
    let mut desk = Desk::new();
    let mut model = desk.session.model().clone();
    let page = &mut model.pages[0];
    page.images = vec![page.bounds()];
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
    let (x, y) = Desk::at(75., 140.);
    desk.send(click(x, y));
    assert_eq!(desk.session.selection().part, Some(Part::Image(0)));
    let initial = desk.session.model().pages[0].annotations.len();
    for (tool, pos) in [(BlankTool::Check, 120.), (BlankTool::Cross, 190.)] {
        desk.view.blank_tool = Some(tool);
        let (x, y) = Desk::at(pos, 180.);
        let drawn = frame(&mut desk, click(x, y)).drawn.unwrap();
        assert!(!drawn.is_more);
        let strokes = &drawn.ink.strokes;
        assert_eq!(strokes[0][1] == strokes[1][0], tool == BlankTool::Check);
        let action = desk
            .session
            .model()
            .draw(
                drawn.page,
                drawn.ink,
                drawn.color,
                Caption {
                    contents: "",
                    author: "",
                },
            )
            .unwrap();
        desk.session.commit(action).unwrap();
    }
    let (x, y) = Desk::at(130., 90.);
    assert!(frame(&mut desk, click(x, y)).drawn.is_none());
    assert_eq!(desk.session.model().pages[0].annotations.len(), initial + 2);
    assert!(desk.session.undo());
    assert_eq!(desk.session.model().pages[0].annotations.len(), initial + 1);
    assert!(desk.session.undo());
    assert_eq!(desk.session.model().pages[0].annotations.len(), initial);
}

#[test]
fn type_at_click_then_commit_or_cancel() {
    for k in [Key::Enter, Key::Escape] {
        let mut desk = Desk::new();
        desk.view.blank_tool = Some(BlankTool::Text);
        let (x, y) = Desk::at(70., 170.);
        desk.send(click(x, y));
        desk.send(vec![Event::Text("Иван".to_owned())]);
        let result = frame(&mut desk, key(k, Modifiers::NONE)).blank_text;
        if k == Key::Escape {
            assert!(result.is_none());
            assert!(frame(&mut desk, Vec::new()).blank_text.is_none());
            continue;
        }
        let (page, text) = result.unwrap();
        assert_eq!(text, "Иван");
        let rect = desk.session.selection().region.unwrap();
        assert!((rect.x - 70.).abs() < 1.);
        assert!((rect.y + rect.height / 2. - 170.).abs() < 1.);
        let edit = desk
            .session
            .model()
            .annotate(page, AnnotationKind::TextBox, rect, &text, "")
            .unwrap();
        desk.session.commit(edit).unwrap();
        assert!(desk.session.undo());
    }
}
