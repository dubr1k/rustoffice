//! Правка слайда, миниатюры и показ в окне без экрана.

use egui::{Event, Key, Modifiers};
use ro_i18n::Language;
use ro_slides::shapes::Geometry;
use ro_slides::{
    Action, Anchor, Caret, Change, EMU_PER_POINT, Effect, Frame, HolderKey, Link, Media,
    Presentation, Recording, Selection, Shape, ShapeId, Slide, SlideId, SlidesSession, Start,
    TextParagraph, TextSpan, Value,
};
use ro_slides_view::{Begin, ShowEvent, SlideShow, SlidesView};
use ro_stage::{Stage, click, click_with, drag, key, press, release, text};
use ro_view_kit::Kit;

const NONE: Modifiers = Modifiers::NONE;
const TITLE: ShapeId = ShapeId(2);
const BOX: ShapeId = ShapeId(3);

/// Слайд 960×540 пунктов на сцене 1008×672 виден в масштабе 1: снизу 84 точки
/// занимают заметки.
struct Desk {
    stage: Stage,
    kit: Kit,
    view: SlidesView,
    session: SlidesSession,
    editable: bool,
}

fn frame(x: i64, y: i64, width: i64, height: i64) -> Frame {
    let [x, y, width, height] = [x, y, width, height].map(|points| points * EMU_PER_POINT);
    Frame {
        x,
        y,
        width,
        height,
        ..Frame::default()
    }
}

fn deck() -> Presentation {
    let title = Shape {
        id: TITLE,
        name: "Заголовок".into(),
        holder: Some(HolderKey {
            kind: Some("title".into()),
            index: None,
        }),
        frame: frame(100, 50, 700, 100),
        text: Some(vec![TextParagraph::plain("Отчёт за Июнь")]),
        anchor: Anchor::Top,
        ..Shape::default()
    };
    let figure = Shape {
        id: BOX,
        name: "Итог".into(),
        frame: frame(200, 300, 100, 60),
        text: Some(vec![
            TextParagraph::plain("один"),
            TextParagraph::plain("два"),
        ]),
        ..Shape::default()
    };
    let slide = |id, shapes, hidden| Slide {
        id: SlideId(id),
        shapes,
        hidden,
        ..Slide::default()
    };
    Presentation {
        slides: vec![
            slide(256, vec![title, figure], false),
            slide(257, Vec::new(), true),
            slide(258, Vec::new(), false),
        ],
        ..Presentation::default()
    }
}

impl Desk {
    fn new() -> Self {
        let mut session = SlidesSession::new(deck());
        session.select(Selection::slide(SlideId(256)));
        let mut desk = Self {
            stage: Stage::new(1008.0, 672.0),
            kit: Kit::new(Language::Russian),
            view: SlidesView::default(),
            session,
            editable: true,
        };
        desk.send(Vec::new());
        desk.click(900.0, 500.0);
        desk
    }

    fn send(&mut self, events: Vec<Event>) {
        for events in [events, Vec::new()] {
            let (kit, view, session) = (&mut self.kit, &mut self.view, &mut self.session);
            let editable = self.editable;
            self.stage.frame(events, |ui| {
                let shown = view.show(ui, kit, session, 1.0, editable, &|_| None);
                assert_eq!(shown.error, None);
            });
        }
    }

    /// Точка слайда в пунктах.
    fn click(&mut self, x: f32, y: f32) {
        self.send(click(x + 24.0, y + 24.0));
        // Следующий щелчок не должен считаться двойным.
        (0..5).for_each(|_| self.send(Vec::new()));
    }

    fn pull(&mut self, from: (f32, f32), to: (f32, f32)) {
        let middle = ((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0);
        self.send(press(from.0 + 24.0, from.1 + 24.0));
        self.send(drag(middle.0 + 24.0, middle.1 + 24.0));
        self.send(drag(to.0 + 24.0, to.1 + 24.0));
        self.send(release(to.0 + 24.0, to.1 + 24.0));
        (0..5).for_each(|_| self.send(Vec::new()));
    }

    fn shape(&self, id: ShapeId) -> &Shape {
        self.session.model().shape(SlideId(256), id).unwrap()
    }
}

#[test]
fn shape_is_selected_moved_and_returned_by_one_undo() {
    let mut desk = Desk::new();
    assert_eq!(desk.session.selection().shape, None);
    desk.pull((250.0, 350.0), (333.0, 371.0));
    assert_eq!(desk.session.selection().shape, Some(BOX));
    let moved = desk.shape(BOX).frame;
    assert_eq!(moved, frame(283, 321, 100, 60));
    for _ in 0..3 {
        desk.send(key(Key::ArrowRight, NONE));
    }
    assert_eq!(desk.shape(BOX).frame.x, (283 + 18) * EMU_PER_POINT);
    desk.session.undo();
    assert_eq!(desk.shape(BOX).frame, moved);
    desk.session.undo();
    assert_eq!(desk.shape(BOX).frame, frame(200, 300, 100, 60));
}

#[test]
fn moved_shape_sticks_to_the_slide_middle() {
    let mut desk = Desk::new();
    // Середина слайда — 480, фигура встала бы на 483.
    desk.pull((250.0, 350.0), (483.0, 391.0));
    assert_eq!(desk.shape(BOX).frame.x, 430 * EMU_PER_POINT);
}

#[test]
fn handle_resizes_and_escape_cancels() {
    let mut desk = Desk::new();
    desk.click(250.0, 350.0);
    desk.pull((300.0, 360.0), (340.0, 377.0));
    assert_eq!(desk.shape(BOX).frame, frame(200, 300, 140, 77));
    desk.send(press(370.0, 354.0));
    desk.send(drag(420.0, 354.0));
    desk.send(key(Key::Escape, NONE));
    desk.send(release(420.0, 354.0));
    assert_eq!(desk.shape(BOX).frame, frame(200, 300, 140, 77));
}

#[test]
fn second_click_edits_the_text() {
    let mut desk = Desk::new();
    desk.click(700.0, 60.0);
    assert_eq!(desk.session.selection().text, None);
    desk.click(700.0, 60.0);
    let end = "Отчёт за Июнь".len();
    assert_eq!(
        desk.session.selection().text,
        Some(TextSpan::caret(Caret::new(0, end)))
    );
    for _ in 0.."Июнь".chars().count() {
        desk.send(key(Key::ArrowLeft, Modifiers::SHIFT));
    }
    for letter in ["И", "ю", "л", "ь"] {
        desk.send(text(letter));
    }
    assert_eq!(desk.shape(TITLE).plain_text(), "Отчёт за Июль");
    desk.send(key(Key::Enter, NONE));
    desk.send(text("итог"));
    desk.send(key(Key::Enter, Modifiers::SHIFT));
    desk.send(text("👍🏽"));
    assert_eq!(desk.shape(TITLE).text.as_ref().unwrap().len(), 2);
    assert_eq!(desk.shape(TITLE).plain_text(), "Отчёт за Июль\nитог\n👍🏽");
    desk.send(key(Key::Backspace, NONE));
    assert_eq!(desk.shape(TITLE).plain_text(), "Отчёт за Июль\nитог\n");
    desk.send(key(Key::Escape, NONE));
    assert_eq!(
        *desk.session.selection(),
        Selection::shape(SlideId(256), TITLE)
    );
    desk.send(key(Key::Escape, NONE));
    assert_eq!(desk.session.selection().shape, None);
}

#[test]
fn composing_over_a_title_only_changes_it_when_confirmed() {
    let mut desk = Desk::new();
    desk.click(700.0, 60.0);
    desk.click(700.0, 60.0);
    for _ in 0..4 {
        desk.send(key(Key::ArrowLeft, Modifiers::SHIFT));
    }
    let selected = desk.session.selection().clone();
    desk.send(vec![Event::Ime(egui::ImeEvent::Preedit {
        text: "Ию".into(),
        active_range_chars: None,
    })]);
    assert_eq!(desk.shape(TITLE).plain_text(), "Отчёт за Июнь");
    assert_eq!(*desk.session.selection(), selected);
    desk.send(vec![Event::Ime(egui::ImeEvent::Commit("Июль".into()))]);
    assert_eq!(desk.shape(TITLE).plain_text(), "Отчёт за Июль");
    assert!(desk.session.undo());
    assert_eq!(desk.shape(TITLE).plain_text(), "Отчёт за Июнь");
    assert!(!desk.session.undo());
}

#[test]
fn caret_moves_between_paragraphs_and_delete_joins_them() {
    let mut desk = Desk::new();
    desk.click(250.0, 350.0);
    desk.send(key(Key::Enter, NONE));
    let place = |desk: &Desk| desk.session.selection().text.unwrap();
    assert_eq!(place(&desk), TextSpan::caret(Caret::new(1, 6)));
    desk.send(key(Key::ArrowUp, NONE));
    assert_eq!(place(&desk).head.paragraph, 0);
    desk.send(key(Key::End, NONE));
    assert_eq!(place(&desk), TextSpan::caret(Caret::new(0, 8)));
    desk.send(key(Key::Delete, NONE));
    assert_eq!(desk.shape(BOX).plain_text(), "одиндва");
    desk.session.undo();
    assert_eq!(desk.shape(BOX).plain_text(), "один\nдва");
}

#[test]
fn turned_shape_is_found_by_its_real_place() {
    let mut model = deck();
    // Фигура 100×20 стоит вертикально вокруг точки (250, 310).
    model.slides[0].shapes[1].frame = Frame {
        rotation: 90 * 60_000,
        ..frame(200, 300, 100, 20)
    };
    let mut desk = Desk::new();
    desk.session = SlidesSession::new(model);
    desk.session.select(Selection::slide(SlideId(256)));
    desk.send(Vec::new());
    desk.click(210.0, 310.0);
    assert_eq!(desk.session.selection().shape, None);
    desk.click(250.0, 350.0);
    assert_eq!(desk.session.selection().shape, Some(BOX));
    // Нижний край на экране — правая сторона фигуры в её осях.
    desk.pull((250.0, 360.0), (250.0, 380.0));
    let found = desk.shape(BOX).frame;
    assert_eq!(found.width, 120 * EMU_PER_POINT);
    let center = (found.x + found.width / 2, found.y + found.height / 2);
    assert_eq!(center, (250 * EMU_PER_POINT, 320 * EMU_PER_POINT));
}

#[test]
fn reading_mode_changes_nothing() {
    let mut desk = Desk::new();
    desk.editable = false;
    desk.pull((250.0, 350.0), (333.0, 371.0));
    desk.click(250.0, 350.0);
    desk.send(text("лишнее"));
    desk.send(key(Key::ArrowRight, NONE));
    assert_eq!(desk.session.model(), &deck());
}

#[test]
fn strip_reports_the_chosen_slide() {
    let mut desk = Desk::new();
    let mut stage = Stage::new(230.0, 500.0);
    let mut picked = Vec::new();
    for events in [Vec::new(), click(100.0, 270.0), Vec::new()] {
        let (kit, view, session) = (&mut desk.kit, &mut desk.view, &desk.session);
        stage.frame(events, |ui| {
            let shown = view.strip(ui, kit, session, &|_| None, true, &mut |_| {});
            picked.extend(shown.picked);
        });
    }
    assert_eq!(picked, [SlideId(258)]);
    assert!(stage.text().contains("Отчёт за Июнь"));
}

#[test]
fn slide_show_skips_hidden_and_ends() {
    let mut desk = Desk::new();
    let model = deck();
    let mut show = SlideShow::start(&model, Begin::Beginning).unwrap();
    let mut run = |desk: &mut Desk, events| {
        let (kit, view) = (&mut desk.kit, &mut desk.view);
        let mut goes_on = true;
        desk.stage.frame(events, |ui| {
            let now = ui.input(|input| input.time) * 1000.0;
            let event = show.show(ui, kit, view, &model, &|_| None, now);
            goes_on = event == ShowEvent::Running;
        });
        (goes_on, show.slide(&model).unwrap().0)
    };
    assert_eq!(run(&mut desk, Vec::new()), (true, 256));
    assert_eq!(run(&mut desk, key(Key::Space, NONE)), (true, 258));
    assert_eq!(run(&mut desk, key(Key::ArrowRight, NONE)), (true, 258));
    assert!(desk.stage.text().contains("Показ окончен"));
    assert_eq!(run(&mut desk, key(Key::ArrowLeft, NONE)), (true, 258));
    assert_eq!(run(&mut desk, key(Key::ArrowLeft, NONE)), (true, 256));
    assert_eq!(run(&mut desk, key(Key::Escape, NONE)), (false, 256));
}

#[test]
fn shift_click_extends_the_selection() {
    let mut desk = Desk::new();
    desk.click(110.0, 60.0);
    desk.click(102.0, 60.0);
    assert_eq!(desk.session.selection().text, Some(TextSpan::default()));
    desk.send(click_with(724.0, 84.0, Modifiers::SHIFT));
    let end = "Отчёт за Июнь".len();
    assert_eq!(
        desk.session.selection().text,
        Some(TextSpan::within(0, 0..end))
    );
}

#[test]
fn several_shapes_move_together_and_return_by_one_undo() {
    let mut desk = Desk::new();
    desk.click(250.0, 350.0);
    desk.send(click_with(724.0, 84.0, Modifiers::SHIFT));
    (0..5).for_each(|_| desk.send(Vec::new()));
    let selection = desk.session.selection().clone();
    assert_eq!(
        (selection.shape, selection.others.as_slice()),
        (Some(TITLE), &[BOX][..])
    );
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(desk.shape(BOX).frame, frame(200, 306, 100, 60));
    assert_eq!(desk.shape(TITLE).frame, frame(100, 56, 700, 100));
    desk.session.undo();
    // Указатель ведёт обе фигуры, хотя взяли одну.
    desk.pull((250.0, 350.0), (263.0, 381.0));
    assert_eq!(desk.shape(BOX).frame, frame(213, 331, 100, 60));
    assert_eq!(desk.shape(TITLE).frame, frame(113, 81, 700, 100));
    desk.session.undo();
    assert_eq!(desk.session.model(), &deck());
    desk.send(key(Key::Delete, NONE));
    assert!(desk.session.model().slides[0].shapes.is_empty());
}

#[test]
fn frame_drawn_around_shapes_selects_them() {
    let mut desk = Desk::new();
    desk.pull((190.0, 280.0), (320.0, 380.0));
    assert_eq!(desk.session.selection().all(), [BOX]);
    desk.pull((50.0, 20.0), (880.0, 400.0));
    assert_eq!(desk.session.selection().all().len(), 2);
}

#[test]
fn top_marker_turns_the_shape_and_yellow_one_changes_it() {
    let mut desk = Desk::new();
    desk.click(250.0, 350.0);
    // Маркер поворота стоит на 22 точки выше фигуры. Её середина — (250, 330).
    desk.pull((250.0, 278.0), (302.0, 331.0));
    assert_eq!(desk.shape(BOX).frame.rotation, 90 * 60_000);
    desk.session.undo();
    let edit = desk.session.model().change_shape(
        SlideId(256),
        BOX,
        ro_i18n::Phrase::new("Форма", "Shape"),
        |shape| shape.geometry = Geometry::preset("roundRect"),
    );
    desk.session.commit(edit.unwrap()).unwrap();
    desk.send(Vec::new());
    // Скругление 16,667 % от меньшей стороны 60 пунктов — 10 пунктов.
    desk.pull((210.0, 300.0), (224.0, 300.0));
    let Geometry::Preset { adjust, .. } = &desk.shape(BOX).geometry else {
        panic!("форма заменилась");
    };
    assert!((adjust[0].1 - 40_000).abs() < 900, "{adjust:?}");
}

#[test]
fn table_cells_are_edited_in_place() {
    let mut desk = Desk::new();
    let place = frame(100, 200, 400, 60);
    let table = Shape::new_table("Таблица", 2, 2, place, "");
    let edit = desk.session.model().add_shape(SlideId(258), table);
    desk.session.commit(edit.unwrap()).unwrap();
    desk.click(150.0, 215.0);
    desk.click(150.0, 215.0);
    assert_eq!(desk.session.selection().cell, Some((0, 0)));
    desk.send(text("а"));
    desk.send(key(Key::Tab, NONE));
    desk.send(text("б"));
    desk.send(key(Key::Tab, NONE));
    desk.send(key(Key::Tab, NONE));
    desk.send(text("г"));
    // Tab за последней ячейкой добавляет строку.
    desk.send(key(Key::Tab, NONE));
    desk.send(text("д"));
    let slide = &desk.session.model().slides[2];
    let table = slide.shapes[0].table.as_ref().unwrap();
    let rows = table.plain();
    assert_eq!(rows, [["а", "б"], ["", "г"], ["д", ""]]);
    desk.send(key(Key::ArrowUp, NONE));
    assert_eq!(desk.session.selection().cell, Some((1, 0)));
}

#[test]
fn text_box_grows_with_its_text() {
    let mut desk = Desk::new();
    let shape = Shape::text_box("Надпись", frame(100, 200, 200, 30), "один");
    let edit = desk.session.model().add_shape(SlideId(258), shape);
    desk.session.commit(edit.unwrap()).unwrap();
    desk.send(key(Key::Enter, NONE));
    desk.send(text("!"));
    let height = |desk: &Desk| desk.session.model().slides[2].shapes[0].frame.height;
    let one = height(&desk);
    desk.send(key(Key::Enter, NONE));
    desk.send(text("два"));
    assert!(height(&desk) > one + 15 * EMU_PER_POINT);
    // Высота — часть той же правки: один шаг отмены на слово, один на абзац.
    desk.session.undo();
    desk.session.undo();
    assert_eq!(height(&desk), one);
}

#[test]
fn dragged_thumbnail_changes_the_order() {
    let mut desk = Desk::new();
    let mut stage = Stage::new(230.0, 500.0);
    let mut moved = Vec::new();
    let events = [
        Vec::new(),
        press(100.0, 50.0),
        drag(100.0, 120.0),
        drag(100.0, 250.0),
        release(100.0, 250.0),
        Vec::new(),
    ];
    for events in events {
        let (kit, view, session) = (&mut desk.kit, &mut desk.view, &desk.session);
        stage.frame(events, |ui| {
            let shown = view.strip(ui, kit, session, &|_| None, true, &mut |_| {});
            moved.extend(shown.moved);
        });
    }
    assert_eq!(moved, [(SlideId(256), 1)]);
}

fn fade(shape: ShapeId, start: Start) -> Effect {
    let visible = Change::Set {
        attribute: "style.visibility".into(),
        value: Value::Text("visible".into()),
    };
    let fade = Change::Filter {
        name: "fade".into(),
        is_out: false,
    };
    Effect {
        shape,
        start,
        preset: 10,
        actions: vec![Action::new(visible, 0, 1), Action::new(fade, 0, 500)],
        ..Effect::default()
    }
}

#[test]
fn slide_show_plays_steps_links_and_covers_the_screen() {
    let mut model = deck();
    model.slides[0].effects = vec![fade(BOX, Start::Click)];
    let title = &mut model.slides[0].shapes[0];
    title.text.as_mut().unwrap()[0].runs[0].link = Some(Link::Address("https://пример.рф".into()));
    let mut desk = Desk::new();
    let mut show = SlideShow::start(&model, Begin::Beginning).unwrap();
    let mut run = |desk: &mut Desk, events| {
        let (kit, view) = (&mut desk.kit, &mut desk.view);
        let mut event = ShowEvent::Running;
        desk.stage.frame(events, |ui| {
            let now = ui.input(|input| input.time) * 1000.0;
            event = show.show(ui, kit, view, &model, &|_| None, now);
        });
        (event, show.slide(&model).unwrap().0)
    };
    let shown = |desk: &Desk| desk.stage.text().contains("один");
    run(&mut desk, Vec::new());
    assert!(!shown(&desk));
    // Первый щелчок показывает фигуру, слайд остаётся.
    assert_eq!(run(&mut desk, key(Key::Space, NONE)).1, 256);
    run(&mut desk, Vec::new());
    assert!(shown(&desk));
    run(&mut desk, key(Key::ArrowLeft, NONE));
    assert!(!shown(&desk));
    // Клавиша B закрывает экран и открывает его снова.
    run(&mut desk, text("b"));
    assert!(!desk.stage.text().contains("Отчёт"));
    run(&mut desk, text("и"));
    assert!(desk.stage.text().contains("Отчёт"));
    // Слайд 960 × 540 занимает всю ширину сцены, заголовок сверху.
    run(&mut desk, click(300.0, 160.0));
    // Первый кадр всплывающего окна только измеряет его.
    run(&mut desk, Vec::new());
    assert!(desk.stage.text().contains("https://пример.рф"));
    let open = desk.stage.find("Открыть").unwrap().center();
    let opened = run(&mut desk, click(open.x, open.y)).0;
    assert_eq!(opened, ShowEvent::Open("https://пример.рф".into()));
    // Номер и Enter переводят на слайд, даже скрытый.
    run(&mut desk, text("2"));
    assert_eq!(run(&mut desk, key(Key::Enter, NONE)).1, 257);
}

#[test]
fn presenter_sees_notes_the_next_step_and_moves_the_show() {
    let mut model = deck();
    model.slides[0].notes = "Сказать про итоги".into();
    model.slides[0].effects = vec![fade(BOX, Start::Click)];
    model.slides[2].notes = "Последнее слово".into();
    let mut desk = Desk::new();
    let mut show = SlideShow::start(&model, Begin::Beginning).unwrap();
    let mut run = |desk: &mut Desk, events| {
        let (kit, view) = (&mut desk.kit, &mut desk.view);
        let mut event = ShowEvent::Running;
        desk.stage.frame(events, |ui| {
            let now = ui.input(|input| input.time) * 1000.0;
            event = show.console(ui, kit, view, &model, &|_| None, "12:30", now);
        });
        (event, show.slide(&model).unwrap().0)
    };
    run(&mut desk, Vec::new());
    let shown = desk.stage.text();
    for text in ["Сказать про итоги", "Слайд 1 из 3", "12:30", "00:00"] {
        assert!(shown.contains(text), "нет «{text}»:\n{shown}");
    }
    // Фигура, которая появится по щелчку, уже видна в следующем шаге и на ленте.
    let count = |desk: &Desk| desk.stage.text().matches("один").count();
    assert_eq!(count(&desk), 2);
    let button = |desk: &Desk, label: &str| desk.stage.find(label).unwrap().center();
    let place = button(&desk, "Дальше");
    assert_eq!(
        run(&mut desk, click(place.x, place.y)),
        (ShowEvent::Running, 256)
    );
    for _ in 0..8 {
        run(&mut desk, Vec::new());
    }
    assert_eq!(count(&desk), 2);
    // Скрытый слайд пропущен, у последнего другие заметки.
    run(&mut desk, key(Key::ArrowRight, NONE));
    run(&mut desk, Vec::new());
    assert!(desk.stage.text().contains("Последнее слово"));
    assert!(desk.stage.text().contains("Конец показа"));
    let end = button(&desk, "Закончить");
    assert_eq!(run(&mut desk, click(end.x, end.y)).0, ShowEvent::Finished);
}

#[test]
fn animation_is_rehearsed_in_the_editor() {
    let mut desk = Desk::new();
    let mut model = deck();
    model.slides[0].effects = vec![fade(BOX, Start::Click), fade(TITLE, Start::Click)];
    desk.session = SlidesSession::new(model.clone());
    desk.session.select(Selection::slide(SlideId(256)));
    desk.view.shows_steps = true;
    desk.send(Vec::new());
    let shown = |desk: &Desk| {
        let text = desk.stage.text();
        (text.contains("один"), text.contains("Отчёт за Июнь"))
    };
    assert_eq!(shown(&desk), (true, true));
    // Номера шагов стоят рядом с фигурами.
    assert!(desk.stage.find("1").is_some() && desk.stage.find("2").is_some());
    desk.view.play(&model, SlideId(256));
    // Кадр длится 0,1 с, каждый эффект — полсекунды.
    let mut seen = Vec::new();
    for _ in 0..20 {
        let (kit, view, session) = (&mut desk.kit, &mut desk.view, &mut desk.session);
        desk.stage.frame(Vec::new(), |ui| {
            view.show(ui, kit, session, 1.0, true, &|_| None);
        });
        if seen.last() != Some(&shown(&desk)) {
            seen.push(shown(&desk));
        }
    }
    assert_eq!(seen, [(false, false), (true, false), (true, true)]);
    assert_eq!(desk.session.model(), &model);
}

#[test]
fn recording_starts_only_after_consent() {
    let recording = Recording {
        media: Media {
            extension: "mp3",
            bytes: b"mp3".as_slice().into(),
        },
        is_video: false,
        size: None,
        duration: Some(1000),
    };
    let model = deck();
    let place = frame(400, 400, 60, 60);
    let edit = model.add_recording(SlideId(256), "Гимн", place, &recording, "");
    let mut session = SlidesSession::new(model);
    session.commit(edit.unwrap()).unwrap();
    let model = session.model().clone();
    let shape = session.selection().shape.unwrap();
    let mut desk = Desk::new();
    let mut show = SlideShow::start(&model, Begin::Beginning).unwrap();
    let mut run = |desk: &mut Desk, events| {
        let (kit, view) = (&mut desk.kit, &mut desk.view);
        let mut event = ShowEvent::Running;
        desk.stage.frame(events, |ui| {
            let now = ui.input(|input| input.time) * 1000.0;
            event = show.show(ui, kit, view, &model, &|_| None, now);
        });
        event
    };
    // Значок записи берётся из презентации: в исходном файле его ещё нет.
    for _ in 0..200 {
        run(&mut desk, Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    assert!(!desk.stage.pictures().is_empty());
    assert!(!desk.stage.text().contains("Гимн"));
    // Щелчок доходит до записи, показ спрашивает.
    run(&mut desk, key(Key::Space, NONE));
    run(&mut desk, Vec::new());
    run(&mut desk, Vec::new());
    let question = "Проигрывать звук и видео этой презентации?";
    assert!(
        desk.stage.text().contains(question),
        "{}",
        desk.stage.text()
    );
    let no = desk.stage.find("Без звука и видео").unwrap().center();
    assert_eq!(run(&mut desk, click(no.x, no.y)), ShowEvent::Running);
    run(&mut desk, Vec::new());
    assert!(!desk.stage.text().contains("Гимн"));
    // Щелчок по самому значку спрашивает снова.
    let at = (430.0 * 1.05, 430.0 * 1.05 + 52.0);
    run(&mut desk, click(at.0, at.1));
    run(&mut desk, Vec::new());
    let yes = desk.stage.find("Проигрывать").unwrap().center();
    let event = run(&mut desk, click(yes.x, yes.y));
    let expected = |own| matches!(own, ShowEvent::Media(SlideId(256), id, _) if id == shape);
    assert!(expected(event));
}

#[test]
fn column_border_and_table_corner_change_the_table() {
    let mut desk = Desk::new();
    let table = Shape::new_table("Таблица", 2, 2, frame(100, 200, 400, 60), "");
    let edit = desk.session.model().add_shape(SlideId(258), table);
    desk.session.commit(edit.unwrap()).unwrap();
    desk.send(Vec::new());
    let own = |desk: &Desk| desk.session.model().slides[2].shapes[0].clone();
    let widths = |desk: &Desk| own(desk).table.unwrap().widths;
    assert_eq!(widths(&desk), [200 * EMU_PER_POINT; 2]);
    // Внутренняя граница делит место между соседями.
    desk.pull((300.0, 215.0), (350.0, 215.0));
    assert_eq!(widths(&desk), [250 * EMU_PER_POINT, 150 * EMU_PER_POINT]);
    // Последняя меняет ширину всей таблицы.
    desk.pull((500.0, 215.0), (520.0, 215.0));
    assert_eq!(own(&desk).frame.width, 420 * EMU_PER_POINT);
    // Маркер угла растягивает столбцы и строки вместе с рамкой.
    // Маркеры остаются и во время правки текста в ячейке.
    desk.click(150.0, 215.0);
    assert!(desk.session.selection().text.is_some());
    let before = own(&desk).frame;
    let corner = (before.y + before.height) as f32 / EMU_PER_POINT as f32;
    desk.pull((520.0, corner), (940.0, corner + 60.0));
    let after = own(&desk);
    assert_eq!(after.frame.width, 840 * EMU_PER_POINT);
    let table = after.table.unwrap();
    assert_eq!(table.widths.iter().sum::<i64>(), after.frame.width);
    let heights: i64 = table.rows.iter().map(|row| row.height).sum();
    assert!((heights - after.frame.height).abs() < 10);
    for _ in 0..3 {
        assert!(desk.session.undo());
    }
    assert_eq!(widths(&desk), [200 * EMU_PER_POINT; 2]);
}

/// Сортировщик на сцене 1008×672: три столбца, слайды 256 и 257 в первой секции,
/// 258 во второй. Миниатюра 210×118.
fn sorter() -> Desk {
    let mut desk = Desk::new();
    let edit = desk.session.model();
    let edit = edit.add_section(SlideId(258), "Итоги", "Начало").unwrap();
    desk.session.commit(edit).unwrap();
    desk.session.select(Selection::shape(SlideId(256), TITLE));
    desk.view.set_sorting(true, &mut desk.session);
    desk.send(Vec::new());
    desk
}

fn place(desk: &Desk) -> (u32, bool) {
    (desk.session.selection().slide.0, desk.view.is_sorting())
}

/// Секции вида `Итоги: 258`.
fn sections(desk: &Desk) -> Vec<String> {
    let deck = desk.session.model();
    let all = deck.sections.iter().enumerate();
    all.map(|(index, section)| {
        let slides = &deck.slides[deck.section_range(index).unwrap()];
        let ids: Vec<String> = slides.iter().map(|slide| slide.id.0.to_string()).collect();
        format!("{}: {}", section.name, ids.join(" "))
    })
    .collect()
}

fn pull_in_sorter(desk: &mut Desk, from: (f32, f32), to: (f32, f32)) {
    desk.send(press(from.0, from.1));
    desk.send(drag((from.0 + to.0) / 2.0, (from.1 + to.1) / 2.0));
    desk.send(drag(to.0, to.1));
    desk.send(release(to.0, to.1));
    (0..5).for_each(|_| desk.send(Vec::new()));
}

#[test]
fn sorter_is_walked_with_keys_and_opens_a_slide() {
    let mut desk = sorter();
    // Выделенная фигура сменилась её слайдом: её в сетке не видно.
    assert_eq!(*desk.session.selection(), Selection::slide(SlideId(256)));
    let text = desk.stage.text();
    assert!(text.contains("Начало") && text.contains("Итоги"), "{text}");
    desk.send(click(100.0, 80.0));
    desk.send(key(Key::ArrowRight, NONE));
    assert_eq!(place(&desk), (257, true));
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(place(&desk), (258, true));
    desk.send(key(Key::Home, NONE));
    assert_eq!(place(&desk), (256, true));
    desk.send(key(Key::Delete, NONE));
    assert_eq!(sections(&desk), ["Начало: 257", "Итоги: 258"]);
    assert_eq!(place(&desk), (257, true));
    desk.session.undo();
    desk.send(key(Key::Enter, NONE));
    assert_eq!(place(&desk), (256, false));
    // Клавиатура досталась слайду: стрелка листает дальше.
    desk.send(key(Key::ArrowDown, NONE));
    assert_eq!(place(&desk), (257, false));
    desk.view.set_sorting(true, &mut desk.session);
    (0..5).for_each(|_| desk.send(Vec::new()));
    let mut twice = click(100.0, 80.0);
    twice.extend(click(100.0, 80.0));
    desk.send(twice);
    assert_eq!(place(&desk), (256, false));
}

#[test]
fn slide_is_dragged_between_sections() {
    let mut desk = sorter();
    let before = desk.session.model().clone();
    // В конец второй секции, за единственный её слайд.
    pull_in_sorter(&mut desk, (100.0, 80.0), (290.0, 260.0));
    assert_eq!(sections(&desk), ["Начало: 257", "Итоги: 258 256"]);
    assert_eq!(place(&desk), (256, true));
    // Один шаг отмены возвращает и порядок, и секции.
    desk.session.undo();
    assert_eq!(*desk.session.model(), before);
    // Перетаскивание на своё место ничего не меняет.
    let depth = desk.session.undo_depth();
    pull_in_sorter(&mut desk, (100.0, 80.0), (140.0, 100.0));
    assert_eq!(desk.session.undo_depth(), depth);
    desk.send(press(100.0, 80.0));
    desk.send(drag(200.0, 200.0));
    desk.send(drag(290.0, 260.0));
    desk.send(key(Key::Escape, NONE));
    desk.send(release(290.0, 260.0));
    assert_eq!(desk.session.undo_depth(), depth);
    // Только чтение: порядок не меняется.
    desk.editable = false;
    pull_in_sorter(&mut desk, (100.0, 80.0), (290.0, 260.0));
    desk.send(key(Key::Delete, NONE));
    assert_eq!(desk.session.undo_depth(), depth);
}

#[test]
fn section_name_is_typed_in_its_heading() {
    let mut desk = sorter();
    desk.view.rename_section(Some(1), &mut desk.session);
    desk.send(Vec::new());
    desk.send(text("Планы"));
    assert_eq!(sections(&desk)[1], "Итоги: 258");
    desk.send(key(Key::Enter, NONE));
    assert_eq!(sections(&desk)[1], "Планы: 258");
    assert!(!desk.view.is_renaming());
    desk.view.rename_section(Some(0), &mut desk.session);
    desk.send(Vec::new());
    desk.send(text("лишнее"));
    desk.send(key(Key::Escape, NONE));
    assert_eq!(sections(&desk)[0], "Начало: 256 257");
    assert!(desk.view.is_sorting());
}

#[test]
fn sorter_draws_only_visible_slides() {
    let mut desk = Desk::new();
    let slides = (0..3_000).map(|at| Slide {
        id: SlideId(256 + at),
        shapes: vec![Shape {
            id: BOX,
            frame: frame(100, 100, 800, 200),
            text: Some(vec![TextParagraph::plain(&format!("№{at}."))]),
            ..Shape::default()
        }],
        ..Slide::default()
    });
    desk.session = SlidesSession::new(Presentation {
        slides: slides.collect(),
        ..Presentation::default()
    });
    desk.session.select(Selection::slide(SlideId(256)));
    desk.view.set_sorting(true, &mut desk.session);
    desk.send(Vec::new());
    let count = |desk: &Desk| desk.stage.text().matches('№').count();
    assert!((9..=20).contains(&count(&desk)), "{}", count(&desk));
    desk.send(click(100.0, 80.0));
    desk.send(key(Key::End, NONE));
    (0..30).for_each(|_| desk.send(Vec::new()));
    assert_eq!(place(&desk), (256 + 2_999, true));
    let text = desk.stage.text();
    assert!(text.contains("№2999.") && !text.contains("№0."), "{text}");
    assert!((3..=20).contains(&count(&desk)), "{}", count(&desk));
}

#[path = "deck/collapse.rs"]
mod collapse;
#[path = "deck/multiple.rs"]
mod multiple;

#[test]
fn guides_use_the_entire_selection_and_undo_one_drag() {
    let mut desk = Desk::new();
    desk.session
        .select(Selection::many(SlideId(256), vec![TITLE, BOX]));
    // Общий центр X равен 450. При сдвиге на 27 привязка добавляет 3.
    desk.pull((250., 350.), (277., 350.));
    assert_eq!(desk.shape(BOX).frame.x, 230 * EMU_PER_POINT);
    assert_eq!(desk.shape(TITLE).frame.x, 130 * EMU_PER_POINT);
    assert!(desk.session.undo());
    assert_eq!(desk.shape(BOX).frame.x, 200 * EMU_PER_POINT);
    assert_eq!(desk.shape(TITLE).frame.x, 100 * EMU_PER_POINT);
}

#[test]
fn guides_shift_locks_one_axis_alt_bypasses_both() {
    for (keys, x, y) in [(Modifiers::SHIFT, 430, 300), (Modifiers::ALT, 433, 331)] {
        let mut desk = Desk::new();
        for mut events in [press(274., 374.), drag(507., 405.), release(507., 405.)] {
            for event in &mut events {
                if let Event::PointerButton { modifiers, .. } = event {
                    *modifiers = keys;
                }
            }
            desk.send(events);
        }
        assert_eq!(desk.shape(BOX).frame, frame(x, y, 100, 60));
    }
}

#[test]
fn guides_label_equal_distances_only_during_the_drag() {
    let mut desk = Desk::new();
    let mut model = deck();
    for (id, x) in [(7, 100), (8, 500)] {
        model.slides[0].shapes.push(Shape {
            id: ShapeId(id),
            frame: frame(x, 300, 100, 60),
            ..Shape::default()
        });
    }
    desk.session = SlidesSession::new(model);
    desk.session.select(Selection::slide(SlideId(256)));
    desk.send(Vec::new());
    desk.send(press(274., 374.));
    desk.send(drag(377., 374.));
    // Два одинаковых промежутка по 100 пунктов.
    assert_eq!(desk.stage.text().matches("3,53 см").count(), 2);
    assert_eq!(desk.shape(BOX).frame.x, 200 * EMU_PER_POINT);
    desk.send(release(377., 374.));
    assert_eq!(desk.shape(BOX).frame.x, 300 * EMU_PER_POINT);
    assert!(!desk.stage.text().contains("3,53 см"));
}

#[test]
fn guides_follow_rotated_outline() {
    let mut desk = Desk::new();
    let mut model = deck();
    model.slides[0].shapes.push(Shape {
        id: ShapeId(7),
        frame: Frame {
            rotation: 5_400_000,
            ..frame(500, 180, 100, 60)
        },
        ..Shape::default()
    });
    desk.session = SlidesSession::new(model);
    desk.session.select(Selection::slide(SlideId(256)));
    desk.send(Vec::new());
    // Левый край повёрнутого прямоугольника находится на X=520.
    desk.pull((250., 350.), (567., 350.));
    assert_eq!(desk.shape(BOX).frame.x, 520 * EMU_PER_POINT);
}

#[test]
fn guides_shift_click_still_extends_and_removes_selection() {
    let mut desk = Desk::new();
    desk.click(250., 350.);
    for count in [2, 1] {
        let events = ro_stage::click_with(724., 84., Modifiers::SHIFT);
        desk.send(events);
        assert_eq!(desk.session.selection().all().len(), count);
        assert!(desk.session.selection().contains(BOX));
        for _ in 0..5 {
            desk.send(Vec::new());
        }
    }
    assert_eq!(desk.shape(TITLE).frame, frame(100, 50, 700, 100));
}

#[test]
fn guides_handle_a_whole_drag_delivered_in_one_frame() {
    let mut desk = Desk::new();
    let mut events = press(274., 374.);
    events.extend(drag(401., 397.));
    events.extend(drag(507., 405.));
    events.extend(release(507., 405.));
    desk.send(events);
    assert_eq!(desk.shape(BOX).frame, frame(430, 331, 100, 60));
    assert!(desk.session.undo());
    assert_eq!(desk.shape(BOX).frame, frame(200, 300, 100, 60));
}

#[test]
fn option_on_rotated_picture_crops_once_and_keeps_frame() {
    let mut desk = Desk::new();
    let mut model = deck();
    let shape = &mut model.slides[0].shapes[1];
    shape.kind = ro_slides::ShapeKind::Picture;
    shape.text = None;
    shape.frame.rotation = 5_400_000;
    shape.frame.flips = (true, false);
    let known = shape.frame;
    desk.session = SlidesSession::new(model);
    desk.session.select(Selection::shape(SlideId(256), BOX));
    desk.send(Vec::new());
    // Левый маркер рамки теперь вверху, отражение меняет правую границу исходника.
    let mut events = press(274., 304.);
    for event in &mut events {
        if let Event::PointerButton { modifiers, .. } = event {
            *modifiers = Modifiers::ALT;
        }
    }
    events.extend(drag(274., 314.));
    events.extend(release(274., 324.));
    desk.send(events);
    assert_eq!(desk.shape(BOX).crop.sides(), [0, 0, 20000, 0]);
    assert_eq!(desk.shape(BOX).frame, known);
    assert!(desk.session.undo());
    assert_eq!(desk.shape(BOX).crop.sides(), [0; 4]);
    assert!(!desk.session.undo());
}

#[test]
fn custom_guides_snap_resize_and_move_without_editing_slide_settings() {
    let mut desk = Desk::new();
    let revision = desk.session.revision();
    assert!(desk.view.guides.add(true, 340.25));
    assert!(!desk.view.guides.add(true, 340.25));
    assert!(!desk.view.guides.add(false, f64::NAN));
    assert_eq!(desk.session.revision(), revision);
    desk.click(250., 350.);
    desk.pull((300., 330.), (337., 330.));
    assert_eq!(
        desk.shape(BOX).frame.width,
        140 * EMU_PER_POINT + EMU_PER_POINT / 4
    );
    assert!(desk.session.undo());
    desk.pull((250., 350.), (287., 350.));
    assert_eq!(
        desk.shape(BOX).frame.x,
        240 * EMU_PER_POINT + EMU_PER_POINT / 4
    );
    desk.view.guides.remove(0);
    assert_eq!(desk.view.guides.lines().count(), 0);
}

#[test]
fn pinch_keeps_the_same_spot_on_the_slide() {
    let mut desk = Desk::new();
    let at = egui::pos2(424., 224.);
    for events in [vec![Event::PointerMoved(at), Event::Zoom(2.)], vec![]] {
        desk.stage.frame(events, |ui| {
            let shown = desk
                .view
                .show(ui, &mut desk.kit, &mut desk.session, 2., true, &|_| None);
            let origin = shown.response.rect.min + egui::Vec2::splat(24.);
            assert!(
                (origin + egui::vec2(800., 400.) - at).length() < 1.,
                "{origin:?}"
            );
        });
    }
}

#[test]
fn pinch_at_margin_does_not_pan_the_slide() {
    let mut desk = Desk::new();
    let at = egui::pos2(4., 4.);
    for (zoom, factor) in [(1.5, 1.5), (3., 2.), (1.5, 0.5)] {
        desk.stage
            .frame(vec![Event::PointerMoved(at), Event::Zoom(factor)], |ui| {
                let shown =
                    desk.view
                        .show(ui, &mut desk.kit, &mut desk.session, zoom, true, &|_| None);
                let origin = shown.response.rect.min;
                assert!(origin.to_vec2().length() < 1., "{origin:?}");
            });
    }
}
