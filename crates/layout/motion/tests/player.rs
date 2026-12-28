//! Показ презентации без окна: щелчки, время и вид фигур.

use ro_motion::{Act, Cue, Moved, Player, settled};
use ro_slides::{
    Action, Change, Direction, Effect, EffectClass, FOREVER, Frame, Key, Part, Presentation, Shape,
    ShapeId, Show, Slide, SlideId, Start, TextParagraph, Transition, TransitionKind, Value,
};

const BOX: ShapeId = ShapeId(2);
const TEXT: ShapeId = ShapeId(3);

fn visibility(value: &str, begin: u32) -> Action {
    let change = Change::Set {
        attribute: "style.visibility".into(),
        value: Value::Text(value.into()),
    };
    Action::new(change, begin, 1)
}

fn fade(is_out: bool) -> Action {
    let name = "fade".to_owned();
    Action::new(Change::Filter { name, is_out }, 0, 1000)
}

fn appear(shape: ShapeId, part: Part, start: Start) -> Effect {
    Effect {
        shape,
        part,
        start,
        actions: vec![visibility("visible", 0), fade(false)],
        ..Effect::default()
    }
}

fn vanish(shape: ShapeId, start: Start) -> Effect {
    Effect {
        shape,
        start,
        class: EffectClass::Exit,
        actions: vec![fade(true), visibility("hidden", 999)],
        ..Effect::default()
    }
}

fn deck(effects: Vec<Effect>) -> Presentation {
    let shape = |id: ShapeId| Shape {
        id,
        frame: Frame::new(0, 0, 1_000_000, 1_000_000),
        text: Some(["а", "б", "в"].map(TextParagraph::plain).to_vec()),
        ..Shape::default()
    };
    let slide = |id: u32, effects| Slide {
        id: SlideId(id),
        shapes: vec![shape(BOX), shape(TEXT)],
        effects,
        ..Slide::default()
    };
    Presentation {
        slides: vec![slide(256, effects), slide(257, Vec::new())],
        ..Presentation::default()
    }
}

fn player(deck: &Presentation) -> Player {
    Player::new(deck, Show::start(deck, 0).unwrap(), 0.0)
}

#[test]
fn shapes_appear_and_leave_by_clicks() {
    let deck = deck(vec![
        appear(BOX, Part::Whole, Start::Click),
        vanish(BOX, Start::After),
        appear(TEXT, Part::Paragraphs(0, 0), Start::Click),
        appear(TEXT, Part::Paragraphs(1, 2), Start::Click),
    ]);
    let mut own = player(&deck);
    let whole = |own: &Player, now: f64| {
        let look = own.looks(&deck, now).remove(&BOX).unwrap().whole;
        (look.is_visible, (look.opacity * 100.0).round() as i32)
    };
    assert_eq!(whole(&own, 5000.0), (false, 100));
    assert_eq!(own.advance(&deck, 10_000.0), Moved::Step);
    assert_eq!(whole(&own, 10_250.0), (true, 25));
    // Исчезновение начинается сразу за появлением.
    assert_eq!(whole(&own, 11_250.0), (true, 75));
    assert!(own.is_moving(11_900.0) && !own.is_moving(12_100.0));
    assert!(!whole(&own, 12_100.0).0);
    let paragraphs = |own: &Player, now: f64| {
        let look = own.looks(&deck, now).remove(&TEXT).unwrap();
        assert!(look.whole.is_visible);
        [0, 1, 2].map(|at| look.paragraphs[&at].is_visible)
    };
    assert_eq!(paragraphs(&own, 12_100.0), [false; 3]);
    own.advance(&deck, 13_000.0);
    assert_eq!(paragraphs(&own, 13_500.0), [true, false, false]);
    // Щелчок посреди эффекта завершает его и начинает следующий.
    own.advance(&deck, 13_100.0);
    let look = own.looks(&deck, 13_600.0).remove(&TEXT).unwrap();
    assert_eq!(look.paragraphs[&0].opacity, 1.0);
    assert!((look.paragraphs[&2].opacity - 0.5).abs() < 1e-9);
    // Назад — на один шаг, потом снова вперёд и на следующий слайд.
    assert!(own.back(&deck, 14_000.0));
    assert_eq!(paragraphs(&own, 15_000.0), [true, false, false]);
    own.advance(&deck, 15_000.0);
    assert_eq!(own.advance(&deck, 16_000.0), Moved::Slide);
    assert_eq!(own.show().index(), 1);
    // Возврат показывает слайд таким, каким его оставили.
    assert!(own.back(&deck, 17_000.0));
    assert_eq!(paragraphs(&own, 17_000.0), [true; 3]);
    assert_eq!(settled(&deck, 0), own.looks(&deck, 17_000.0));
}

#[test]
fn transition_delays_the_animation_and_the_slide_leaves_by_itself() {
    let mut deck = deck(vec![appear(BOX, Part::Whole, Start::After)]);
    deck.slides[0].transition = Some(Transition {
        kind: Some(TransitionKind::Push(Direction::Left)),
        duration: 500,
        on_click: false,
        after: Some(200),
        steps: Vec::new(),
    });
    let mut own = player(&deck);
    assert!(own.passage(250.0).is_some() && own.passage(500.0).is_none());
    let opacity = |own: &Player, now: f64| own.looks(&deck, now)[&BOX].whole.opacity;
    assert!((opacity(&own, 1000.0) - 0.5).abs() < 1e-9);
    // Слайд ждёт конца анимации, хотя его время вышло раньше.
    assert_eq!(own.leaves_at(), Some(1500.0));
    assert!(!own.answers_clicks());
    // Щелчок клавишей заканчивает переход сразу.
    let mut quick = player(&deck);
    assert_eq!(quick.advance(&deck, 100.0), Moved::Slide);
    assert_eq!(own.advance(&deck, 1500.0), Moved::Slide);
    assert!(own.answers_clicks() && own.leaves_at().is_none());
}

#[test]
fn timed_slide_starts_its_steps_without_clicks() {
    let mut deck = deck(vec![
        appear(BOX, Part::Whole, Start::Click),
        appear(BOX, Part::Whole, Start::Click),
    ]);
    let timed = |steps: Vec<u32>| {
        Some(Transition {
            after: Some(9000),
            steps,
            ..Transition::default()
        })
    };
    // Без записи шаги делят время слайда поровну.
    deck.slides[0].transition = timed(Vec::new());
    let mut own = player(&deck);
    assert_eq!(own.moves_at(), Some(3000.0));
    assert_eq!(own.advance(&deck, 3000.0), Moved::Step);
    assert_eq!(own.moves_at(), Some(6000.0));
    assert_eq!(player(&deck).by_hand().moves_at(), None);
    deck.slides[0].transition = timed(vec![500, 700]);
    let mut own = player(&deck);
    assert_eq!(own.moves_at(), Some(500.0));
    own.advance(&deck, 500.0);
    own.advance(&deck, 700.0);
    assert_eq!(own.moves_at(), own.leaves_at());
}

#[test]
fn recordings_get_their_commands_in_time() {
    let media = |start: Start, command: &str, begin: u32| Effect {
        class: EffectClass::Media,
        actions: vec![Action::new(
            Change::Command {
                name: command.into(),
            },
            begin,
            1,
        )],
        ..appear(BOX, Part::Whole, start)
    };
    let mut pause = media(Start::Click, "togglePause", 0);
    pause.trigger = Some(BOX);
    let deck = deck(vec![
        media(Start::With, "playFrom(1.5)", 400),
        media(Start::Click, "stop", 0),
        media(Start::With, "unknown", 0),
        pause,
    ]);
    let mut own = player(&deck);
    let cue = |act: Act| Some(Cue { shape: BOX, act });
    assert_eq!(own.take_cue(399.0), None);
    assert_eq!(own.take_cue(400.0), cue(Act::Play(1500)));
    assert_eq!(own.take_cue(500.0), None);
    assert!(own.trigger(BOX, 600.0));
    assert_eq!(own.take_cue(600.0), cue(Act::Toggle));
    assert_eq!(own.advance(&deck, 700.0), Moved::Step);
    assert_eq!(own.take_cue(700.0), cue(Act::Stop));
    assert_eq!(own.take_cue(700.0), None);
}

#[test]
fn click_on_a_shape_starts_its_own_animation() {
    let mut own = appear(TEXT, Part::Whole, Start::Click);
    own.trigger = Some(BOX);
    let deck = deck(vec![own]);
    let mut own = player(&deck);
    assert!(own.has_trigger(BOX) && !own.has_trigger(TEXT));
    let shown = |own: &Player, now| own.looks(&deck, now)[&TEXT].whole.is_visible;
    assert!(!shown(&own, 100.0));
    assert!(own.trigger(BOX, 200.0) && !own.trigger(TEXT, 200.0));
    assert!(shown(&own, 300.0));
    // Обычный щелчок сразу переводит дальше: общих шагов нет.
    assert_eq!(own.advance(&deck, 400.0), Moved::Slide);
}

#[test]
fn endless_effect_moves_until_the_slide_changes() {
    let turn = Change::Turn {
        from: 0,
        to: 360 * 60_000,
    };
    let spin = Effect {
        shape: BOX,
        class: EffectClass::Emphasis,
        start: Start::With,
        actions: vec![Action {
            repeat: FOREVER,
            ..Action::new(turn, 0, 1000)
        }],
        ..Effect::default()
    };
    let gone = Effect {
        shape: ShapeId(99),
        ..spin.clone()
    };
    let deck = deck(vec![spin, gone, appear(TEXT, Part::Whole, Start::Click)]);
    let mut own = player(&deck);
    let turned = |own: &Player, now| own.looks(&deck, now)[&BOX].whole.turn;
    assert!((turned(&own, 1250.0) - 90.0).abs() < 1e-6);
    own.advance(&deck, 2000.0);
    assert!((turned(&own, 10_500.0) - 180.0).abs() < 1e-6);
    assert!(own.is_moving(1e9));
    assert!(!own.looks(&deck, 0.0).contains_key(&ShapeId(99)));
}

#[test]
fn grow_and_fly_change_the_place() {
    let key = |at, value: &str| Key {
        at,
        value: Value::Text(value.into()),
        formula: None,
    };
    let fly = Change::Animate {
        attribute: "ppt_x".into(),
        keys: vec![key(0, "0-#ppt_w/2"), key(100_000, "#ppt_x")],
    };
    let grow = Change::Scale {
        from: (100_000, 100_000),
        to: (150_000, 50_000),
    };
    let deck = deck(vec![Effect {
        shape: BOX,
        start: Start::With,
        actions: vec![Action::new(fly, 0, 100), Action::new(grow, 0, 100)],
        ..Effect::default()
    }]);
    let look = player(&deck)
        .looks(&deck, 100.0)
        .remove(&BOX)
        .unwrap()
        .whole;
    assert!((look.place.x - look.base.x).abs() < 1e-9);
    assert!((look.place.width / look.base.width - 1.5).abs() < 1e-9);
    assert!((look.place.height / look.base.height - 0.5).abs() < 1e-9);
    let look = player(&deck).looks(&deck, 0.0).remove(&BOX).unwrap().whole;
    assert!((look.place.x + look.base.width / 2.0).abs() < 1e-9);
}

#[test]
fn preview_holds_instant_effects_triggers_and_slide_transitions() {
    let instant_in = ro_slides::Preset::by_code("appear")
        .unwrap()
        .build(BOX, None);
    let instant_out = ro_slides::Preset::by_code("disappear")
        .unwrap()
        .build(BOX, None);
    let mut triggered = ro_slides::Preset::by_code("fade")
        .unwrap()
        .build(TEXT, None);
    triggered.trigger = Some(BOX);

    let mut deck = deck(vec![instant_in, instant_out, triggered]);
    let mut own = Player::preview(&deck, Show::start(&deck, 0).unwrap(), None, 1000.0);
    // До первого шага фигура с эффектом «Возникновение» скрыта, чтобы было видно само появление.
    assert!(own.rehearse_slide(1000.0));
    assert!(!own.looks(&deck, 1100.0)[&BOX].whole.is_visible);
    // После короткой вводной паузы срабатывает шаг 1 (Возникновение, 0 мс) и удерживается.
    assert!(own.rehearse_slide(1250.0));
    assert!(own.looks(&deck, 1300.0)[&BOX].whole.is_visible);
    assert!(own.rehearse_slide(1400.0));
    // Затем срабатывает шаг 2 (Исчезновение, 0 мс) и тоже удерживается.
    assert!(own.rehearse_slide(1600.0));
    assert!(!own.looks(&deck, 1650.0)[&BOX].whole.is_visible);
    // После основных шагов проигрывается и триггерный эффект на второй фигуре, не меняя слайд.
    assert!(own.rehearse_slide(1950.0));
    assert!((own.looks(&deck, 2200.0)[&TEXT].whole.opacity - 0.5).abs() < 1e-6);
    assert!(own.rehearse_slide(2400.0));
    assert!(!own.rehearse_slide(2600.0));
    assert_eq!(own.show().index(), 0);

    // Предпросмотр второго слайда передаёт номер первого слайда в переход.
    deck.slides[1].transition = Some(Transition {
        kind: Some(TransitionKind::Push(Direction::Left)),
        duration: 400,
        ..Transition::default()
    });
    let mut second = Player::preview(&deck, Show::start(&deck, 1).unwrap(), Some(0), 0.0);
    let passage = second
        .passage(200.0)
        .expect("переход со слайда 1 на слайд 2");
    assert_eq!(passage.from, Some(0));
    assert!(second.rehearse_slide(200.0));
    assert!(!second.rehearse_slide(450.0));
}
