use super::*;
use egui::{Event, Key, Modifiers, Rect, vec2};
use ro_stage::{Stage, click, drag, key, press, release};

struct Desk {
    stage: Stage,
    draft: frame::Draft,
    output: Vec<Request>,
}

impl Desk {
    fn new() -> Self {
        Self {
            stage: Stage::new(330., 540.),
            draft: frame::Draft::default(),
            output: Vec::new(),
        }
    }

    fn send(&mut self, events: Vec<Event>) -> Rect {
        let Self {
            stage,
            draft,
            output,
        } = self;
        let mut area = Rect::NOTHING;
        stage.frame(events, |ui| {
            area = draft
                .show(ui, ro_pdf::Rect::new(0., 0., 240., 120.), |_, _| {})
                .unwrap();
            margins(ui, Language::Russian, draft, output);
        });
        area
    }

    fn pull(&mut self, area: Rect, from: [f32; 2], to: [f32; 2]) {
        let at = |[x, y]: [f32; 2]| area.min + area.size() * vec2(x, y) / 100.;
        let (a, b) = (at(from), at(to));
        self.send(
            [
                press(a.x, a.y),
                drag(b.x, b.y),
                release(b.x, b.y),
                drag(a.x, a.y),
            ]
            .concat(),
        );
    }
}

#[test]
fn fast_draw_move_resize_and_apply_one_image_crop() {
    let mut desk = Desk::new();
    let area = desk.send(Vec::new());
    assert!((area.width() / area.height() - 2.).abs() < 0.01);
    desk.pull(area, [80., 70.], [10., 20.]);
    assert_eq!(desk.draft.sides, [10, 20, 20, 30]);
    // Рамка сохраняет ширину и высоту, даже упираясь в угол.
    desk.pull(area, [45., 45.], [70., 10.]);
    assert_eq!(desk.draft.sides, [30, 0, 0, 50]);
    desk.pull(area, [30., 50.], [10., 95.]);
    assert_eq!(desk.draft.sides, [10, 0, 0, 5]);
    assert!(desk.output.is_empty());
    desk.send(Vec::new());
    let button = desk.stage.find("Применить обрезку").unwrap().center();
    desk.send(click(button.x, button.y));
    assert!(matches!(
        desk.output.as_slice(),
        [Request::PdfImage(Task::Crop([10, 0, 0, 5]))]
    ));
    assert_eq!(desk.draft.sides, [0; 4]);
}

#[test]
fn adjust_manual_margins_cancel_drag_and_reset_without_editing() {
    let mut desk = Desk::new();
    desk.draft.sides = [10, 20, 20, 30];
    let area = desk.send(Vec::new());
    let start = area.min + area.size() * vec2(0.1, 0.5);
    let end = area.right_center();
    desk.send(press(start.x, start.y));
    desk.send(drag(end.x, end.y));
    assert_eq!(desk.draft.sides, [79, 20, 20, 30]);
    desk.send(key(Key::Escape, Modifiers::NONE));
    desk.send(release(end.x, end.y));
    assert_eq!(desk.draft.sides, [10, 20, 20, 30]);
    let reset = desk.stage.find("Сбросить рамку").unwrap().center();
    desk.send(click(reset.x, reset.y));
    assert_eq!(desk.draft.sides, [0; 4]);
    assert!(desk.output.is_empty());
}

#[test]
fn inspector_keeps_the_frame_until_confirmed() {
    let mut stage = Stage::new(340., 760.);
    let mut output = Vec::new();
    let rect = ro_pdf::Rect::new(10., 20., 240., 120.);
    let mut preview = Preview {
        page: &ro_pdf::Page::blank(300., 400.),
        view: None,
        editable: true,
    };
    let mut show = |ui: &mut Ui| tools(ui, Language::English, &mut preview, rect, &mut output);
    stage.frame(Vec::new(), &mut show);
    let at = stage.find("Crop image").unwrap().center();
    stage.frame(click(at.x, at.y), &mut show);
    stage.frame(Vec::new(), &mut show);
    stage.frame(Vec::new(), &mut show);
    let middle = stage.find("100% × 100%").unwrap().center();
    let from = middle - vec2(54., 27.);
    let to = middle + vec2(54., 27.);
    stage.frame(
        [press(from.x, from.y), drag(to.x, to.y), release(to.x, to.y)].concat(),
        &mut show,
    );
    stage.frame(Vec::new(), &mut show);
    let apply = stage.find("Apply crop").unwrap().center();
    stage.frame(click(apply.x, apply.y), &mut show);
    let [Request::PdfImage(Task::Crop(sides))] = &output[..] else {
        panic!("ожидалась одна команда обрезки")
    };
    assert!(sides.iter().all(|side| (25..=32).contains(side)));
}
