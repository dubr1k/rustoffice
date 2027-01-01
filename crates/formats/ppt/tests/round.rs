//! Презентация возвращается в PowerPoint 97–2003 и читается обратно такой же.

use ro_codecs::Limits;
use ro_ppt::{PptError, read, write};
use ro_slides::shapes::{Color, Fill};
use ro_slides::{
    Bullet, Cell, Count, Digits, Frame, Group, Layout, Link, Master, Presentation, Row, Shape,
    ShapeId, ShapeKind, Slide, SlideId, TabKind, TabStop, Table, Tabs, TextParagraph, TextRun,
    TextStyle, Transition, TransitionKind,
};

fn shape(id: u32, place: (i64, i64), text: &str) -> Shape {
    Shape {
        id: ShapeId(id),
        name: format!("Фигура {id}"),
        frame: Frame::new(place.0, place.1, 1_828_800, 914_400),
        text: Some(vec![TextParagraph::plain(text)]),
        wraps: true,
        ..Shape::default()
    }
}

fn letters() -> Count {
    Count {
        digits: Digits::Letters,
        start: 3,
        ..Count::from("%)")
    }
}

fn tabs() -> Tabs {
    let stop = |at, kind| TabStop { at, kind };
    Tabs {
        step: Some(577_850),
        stops: Some(vec![
            stop(857_250, TabKind::Start),
            stop(1_714_500, TabKind::Decimal),
        ]),
    }
}

fn sample() -> Presentation {
    let mut words = shape(2, (914_400, 914_400), "жирный и ссылка");
    let line = &mut words.text.as_mut().unwrap()[0];
    line.bullet = Some(Some(Bullet::Number(letters())));
    line.tabs = tabs();
    line.runs = vec![
        TextRun {
            text: "жирный и ".to_owned(),
            style: TextStyle {
                bold: Some(true),
                centipoints: Some(2400),
                ..TextStyle::default()
            },
            ..TextRun::default()
        },
        TextRun {
            text: "ссылка".to_owned(),
            link: Some(Link::Address("https://example.com/".to_owned())),
            ..TextRun::default()
        },
    ];
    let mut turned = shape(3, (3_657_600, 914_400), "на боку");
    turned.frame.rotation = 5_400_000;
    turned.look.fill = Fill::Solid(Color::rgb([0x11, 0x22, 0x33]));
    turned.link = Some(Link::Slide(SlideId(257)));
    let table = Shape {
        id: ShapeId(4),
        kind: ShapeKind::Table,
        frame: Frame::new(914_400, 2_743_200, 1_828_800, 914_400),
        table: Some(Table {
            widths: vec![914_400, 914_400],
            rows: vec![Row {
                height: 914_400,
                cells: vec![Cell::new("один"), Cell::new("два")],
                ..Row::default()
            }],
            ..Table::default()
        }),
        ..Shape::default()
    };
    Presentation {
        width: 9_144_000,
        height: 6_858_000,
        masters: vec![Master::default().into()],
        layouts: vec![Layout {
            name: "Простой".to_owned(),
            shows_master: true,
            ..Layout::default()
        }]
        .into(),
        slides: vec![
            Slide {
                id: SlideId(256),
                shapes: vec![words, turned, table],
                notes: "первая\nвторая".to_owned(),
                shows_master: true,
                transition: Some(Transition {
                    kind: Some(TransitionKind::Dissolve),
                    after: Some(5000),
                    ..Transition::default()
                }),
                ..Slide::default()
            },
            Slide {
                id: SlideId(257),
                hidden: true,
                shows_master: true,
                ..Slide::default()
            },
        ],
        ..Presentation::default()
    }
}

fn again(deck: &Presentation) -> Presentation {
    let limits = Limits::default();
    let (bytes, _) = write(deck, &|_| None, &limits).unwrap();
    let root = ro_compound::open(&bytes, &limits).unwrap();
    read(&root, &[]).unwrap().deck
}

#[test]
fn a_presentation_returns_the_same() {
    let deck = again(&sample());
    assert_eq!((deck.width, deck.height), (9_144_000, 6_858_000));
    assert_eq!(deck.layouts[0].name, "Простой");
    let slide = &deck.slides[0];
    assert_eq!(slide.notes, "первая\nвторая");
    let change = slide.transition.as_ref().unwrap();
    assert_eq!(change.kind, Some(TransitionKind::Dissolve));
    assert_eq!(change.after, Some(5000));
    assert!(deck.slides[1].hidden);

    let [words, turned, table] = slide.shapes.as_slice() else {
        panic!("{:?}", slide.shapes);
    };
    let line = &words.text.as_ref().unwrap()[0];
    assert_eq!(line.bullet, Some(Some(Bullet::Number(letters()))));
    assert_eq!(line.tabs.over(&words.body.levels[0].tabs), tabs());
    assert_eq!(line.runs[0].style.bold, Some(true));
    assert_eq!(line.runs[0].style.centipoints, Some(2400));
    assert_eq!(
        line.runs[1].link,
        Some(Link::Address("https://example.com/".to_owned()))
    );
    assert_eq!(turned.frame.rotation, 5_400_000);
    assert_eq!(turned.frame.width, 1_828_800);
    assert_eq!(turned.link, Some(Link::Slide(SlideId(257))));
    assert_eq!(table.kind, ShapeKind::Table);
    assert_eq!(table.table.as_ref().unwrap().plain(), [["один", "два"]]);
}

#[test]
fn too_many_slides_are_refused() {
    let mut deck = sample();
    let slide = deck.slides[1].clone();
    deck.slides.resize(5001, slide);
    let result = write(&deck, &|_| None, &Limits::default());
    assert_eq!(result.unwrap_err(), PptError::TooLarge);
}

#[test]
fn a_group_on_its_side_keeps_its_shape() {
    let inner = shape(4, (0, 0), "внутри");
    let space = Frame::new(0, 0, 1_828_800, 914_400);
    let mut frame = Frame::new(914_400, 914_400, 3_657_600, 914_400);
    frame.rotation = 18_792_000;
    frame.flips = (true, false);
    let group = Shape {
        id: ShapeId(3),
        name: "Группа".to_owned(),
        frame,
        kind: ShapeKind::Group,
        text: None,
        group: Some(Group {
            space,
            shapes: vec![inner],
        }),
        ..Shape::default()
    };
    let mut deck = sample();
    deck.slides[1].shapes = vec![group];
    let read = &again(&deck).slides[1].shapes[0];
    let close = |a: i64, b: i64| (a - b).abs() < 3_200;
    let own = &read.frame;
    assert!(close(own.x, frame.x) && close(own.y, frame.y), "{own:?}");
    assert!(close(own.width, frame.width) && close(own.height, frame.height));
    assert!(close(own.rotation, frame.rotation) && own.flips == frame.flips);
}

#[test]
fn automatic_date_stays_a_field_next_to_fixed_text() {
    let mut deck = sample();
    let mut own = shape(41, (1200, 2400), "24.12.2026 ");
    own.text.as_mut().unwrap()[0].runs.push(TextRun {
        text: "2026-12-24".into(),
        locked: true,
        date_format: Some(0),
        ..TextRun::default()
    });
    deck.slides[1].shapes = vec![own];
    let limits = Limits::default();
    let (bytes, _) = write(&deck, &|_| None, &limits).unwrap();
    let root = ro_compound::open(&bytes, &limits).unwrap();
    for (seconds, expected) in [(0, "1970-01-01"), (86400, "1970-01-02")] {
        let loaded = ro_ppt::read_at(&root, &[], ro_codecs::Moment(seconds)).unwrap();
        let runs = &loaded.deck.slides[1].shapes[0].text.as_ref().unwrap()[0].runs;
        assert_eq!(runs[0].date_format, None);
        assert!(runs[0].text.starts_with("24.12.2026"));
        assert_eq!(runs[1].date_format, Some(0));
        assert!(runs[1].locked);
        assert_eq!(runs[1].text, expected);
    }
}

#[test]
fn circular_gradient_warns_and_preserves_focus_and_colors() {
    use ro_slides::shapes::{Gradient, GradientKind, Stop};
    let mut deck = sample();
    let focus = [25000, 75000, 75000, 25000];
    let mut own = shape(41, (1200, 2400), "A");
    let stops = vec![
        Stop {
            at: 0,
            color: Color::rgb([21, 45, 87]),
        },
        Stop {
            at: 100000,
            color: Color::rgb([195, 98, 23]),
        },
    ];
    own.look.fill = Fill::Gradient(Gradient {
        kind: GradientKind::Circle { focus },
        stops: stops.clone(),
        turns: true,
    });
    own.own.fill = true;
    deck.slides[1].shapes = vec![own];
    let limits = Limits::default();
    let (bytes, notes) = write(&deck, &|_| None, &limits).unwrap();
    assert!(
        notes
            .iter()
            .any(|note| note.get(ro_i18n::Language::Russian).contains("круговой"))
    );
    let root = ro_compound::open(&bytes, &limits).unwrap();
    let loaded = read(&root, &[]).unwrap();
    let Fill::Gradient(actual) = &loaded.deck.slides[1].shapes[0].look.fill else {
        panic!()
    };
    assert_eq!(actual.kind, GradientKind::Rectangle { focus });
    assert_eq!(actual.stops, stops);
}

#[test]
fn custom_show_remains_editable_and_keeps_repeated_stops() {
    use ro_slides::{CustomShow, ShowOptions, SlidesSession};
    let mut deck = sample();
    deck.slides[1].id = SlideId(980);
    deck.slides[0].shapes[1].link = Some(Link::Slide(SlideId(980)));
    deck.custom_shows = [
        CustomShow {
            id: 19,
            name: "Основной".into(),
            slides: vec![SlideId(256)],
        },
        CustomShow {
            id: 52,
            name: "Вопросы 🌊".into(),
            slides: vec![SlideId(980), SlideId(256), SlideId(980)],
        },
    ]
    .into();
    deck.show_options = ShowOptions {
        custom: Some(52),
        loops: true,
        uses_timings: false,
        plays_voice: false,
    };
    let loaded = again(&deck);
    let id = loaded.show_options.custom.unwrap();
    let show = loaded.custom_show(id).unwrap();
    assert_eq!(show.name, "Вопросы 🌊");
    assert_eq!(show.slides, [SlideId(257), SlideId(256), SlideId(257)]);
    assert_eq!(
        loaded.show_options,
        ShowOptions {
            custom: Some(id),
            ..deck.show_options
        }
    );
    let order = [SlideId(256), SlideId(256), SlideId(257)];
    let edit = loaded
        .change_custom_show(id, Some("Обзор"), Some(&order))
        .unwrap();
    let mut session = SlidesSession::new(loaded.clone());
    session.commit(edit).unwrap();
    let changed = again(session.model());
    assert_eq!(changed.custom_show(id).unwrap().name, "Обзор");
    assert_eq!(changed.custom_show(id).unwrap().slides, order);
    assert_eq!(changed.custom_shows[0], loaded.custom_shows[0]);
    assert_eq!(changed.slides[0].notes, "первая\nвторая");
    assert_eq!(
        changed.slides[0].shapes[1].link,
        Some(Link::Slide(SlideId(257)))
    );
    assert!(changed.slides[1].hidden);
    assert!(session.undo());
    assert_eq!(session.model().custom_shows, loaded.custom_shows);
    assert!(session.redo());
    assert_eq!(session.model().custom_shows, changed.custom_shows);
}

#[test]
fn refuse_a_truncated_or_dangling_custom_show() {
    let mut deck = sample();
    let export = |deck: &Presentation| write(deck, &|_| None, &Limits::default());
    deck.custom_shows = [ro_slides::CustomShow {
        id: 2,
        name: format!("{}🌊", "Я".repeat(30)),
        slides: vec![SlideId(256)],
    }]
    .into();
    assert!(export(&deck).is_err());
    let show = &mut std::sync::Arc::make_mut(&mut deck.custom_shows)[0];
    show.name = "Обзор".into();
    show.slides.push(SlideId(999));
    assert!(export(&deck).is_err());
}

#[test]
fn broken_persistent_id_drops_a_whole_show_only_with_notice() {
    let limits = Limits::default();
    let mut deck = sample();
    deck.custom_shows = [ro_slides::CustomShow {
        id: 2,
        name: "Оба".into(),
        slides: vec![SlideId(256), SlideId(257)],
    }]
    .into();
    deck.show_options.custom = Some(2);
    let (bytes, _) = write(&deck, &|_| None, &limits).unwrap();
    let mut root = ro_compound::open(&bytes, &limits).unwrap();
    let mut stream = root.stream("PowerPoint Document").unwrap().to_vec();
    let doc = ro_odraw::Records::new(&stream).next().unwrap();
    let list = doc.child(0x410).unwrap();
    let show = list.child(0x411).unwrap();
    let ids = show.child(0x412).unwrap();
    let second = doc.at + list.at + show.at + ids.at + 4;
    stream[second..second + 4].copy_from_slice(&999_u32.to_le_bytes());
    root.set_stream("PowerPoint Document", stream);
    let loaded = read(&root, &[]).unwrap();
    assert!(loaded.deck.custom_shows.is_empty());
    assert_eq!(loaded.deck.show_options.custom, None);
    assert_eq!(loaded.deck.slides.len(), 2);
    assert!(
        loaded
            .notices
            .iter()
            .any(|message| message.english.contains("shows"))
    );
}

#[test]
fn edit_a_binary_table_and_keep_merged_header_and_borders() {
    use ro_slides::{SlidesSession, TextPlace, shapes::Line};
    let mut deck = sample();
    let object = &mut deck.slides[0].shapes[2];
    object.frame.height *= 2;
    let table = object.table.as_mut().unwrap();
    let mut header = Cell::new("Счёт");
    header.span = (2, 1);
    header.fill = Some(Fill::Solid(Color::rgb([0x11, 0x33, 0x77])));
    let line = Line {
        fill: Fill::Solid(Color::rgb([0, 0, 0])),
        width: 12700,
        ..Line::default()
    };
    header.borders[3] = Some(line.clone());
    let mut covered = Cell::new("");
    covered.is_covered = true;
    covered.span = (0, 1);
    table.rows.insert(
        0,
        Row {
            height: 914_400,
            cells: vec![header, covered],
            ..Row::default()
        },
    );
    table.rows[1].cells[0].borders[2] = Some(line);
    table.rows[1].cells[1] = Cell::new("");
    let loaded = again(&deck);
    let shape = &loaded.slides[0].shapes[2];
    assert_eq!(shape.kind, ShapeKind::Table);
    let cell = TextPlace {
        slide: loaded.slides[0].id,
        shape: shape.id,
        cell: Some((1, 1)),
    };
    let edit = loaded.set_text(cell, "обновлено").unwrap();
    let mut session = SlidesSession::new(loaded.clone());
    session.commit(edit).unwrap();
    let saved = again(session.model());
    let table = saved.slides[0].shapes[2].table.as_ref().unwrap();
    assert_eq!(table.plain(), [["Счёт", ""], ["один", "обновлено"]]);
    let first = table.cell((0, 0)).unwrap();
    assert_eq!(first.span, (2, 1));
    assert!(table.cell((0, 1)).unwrap().is_covered);
    assert_eq!(
        first.fill,
        Some(Fill::Solid(Color::rgb([0x11, 0x33, 0x77])))
    );
    assert!(!first.borders[3].as_ref().unwrap().is_none());
    assert!(
        !table.cell((1, 0)).unwrap().borders[2]
            .as_ref()
            .unwrap()
            .is_none()
    );
    assert_eq!(saved.slides[0].notes, loaded.slides[0].notes);
    assert_eq!(
        saved.slides[0].shapes[1].link,
        loaded.slides[0].shapes[1].link
    );
    assert!(session.undo());
    assert_eq!(session.model().slides[0].shapes[2], *shape);
    assert!(session.redo());
    assert_eq!(
        again(session.model()).slides[0].shapes[2]
            .table
            .as_ref()
            .unwrap()
            .plain(),
        table.plain()
    );
}

#[test]
fn ambiguous_grid_warns_and_preserves_a_group_instead_of_guessing_cells() {
    let limits = Limits::default();
    let mut deck = sample();
    let table = deck.slides[0].shapes[2].table.as_mut().unwrap();
    let cells = &mut table.rows[0].cells;
    cells[0].span = (2, 1);
    cells[1].span = (0, 1);
    cells[1].is_covered = true;
    let (bytes, notices) = write(&deck, &|_| None, &limits).unwrap();
    assert!(
        notices
            .iter()
            .any(|message| message.english.contains("groups of shapes"))
    );
    assert!(
        notices
            .iter()
            .any(|message| message.english.contains("covered by a merge"))
    );
    let root = ro_compound::open(&bytes, &limits).unwrap();
    let loaded = read(&root, &[]).unwrap();
    let group = loaded.deck.slides[0].shapes[2].group.as_ref().unwrap();
    assert_eq!(group.shapes[0].plain_text(), "один");
}

#[test]
fn damaged_row_sizes_keep_text_and_warn_instead_of_collapsing_a_table() {
    let limits = Limits::default();
    let (bytes, notices) = write(&sample(), &|_| None, &limits).unwrap();
    assert!(
        !notices
            .iter()
            .any(|message| message.english.contains("groups of shapes"))
    );
    let mut root = ro_compound::open(&bytes, &limits).unwrap();
    let mut stream = root.stream("PowerPoint Document").unwrap().to_vec();
    // Массив высот строк OfficeArt. Подменяем высоту единственной строки.
    let pattern = [0xA0, 0xC3, 10, 0, 0, 0, 1, 0, 1, 0, 4, 0];
    let start = stream
        .windows(pattern.len())
        .position(|candidate| candidate == pattern)
        .unwrap()
        + pattern.len();
    stream[start..start + 4].copy_from_slice(&0_i32.to_le_bytes());
    root.set_stream("PowerPoint Document", stream);
    let loaded = read(&root, &[]).unwrap();
    assert!(
        loaded
            .notices
            .iter()
            .any(|message| message.english.contains("groups of shapes"))
    );
    let group = loaded.deck.slides[0].shapes[2].group.as_ref().unwrap();
    let texts: Vec<_> = group.shapes.iter().map(Shape::plain_text).collect();
    assert_eq!(texts, ["один", "два"]);
}

#[test]
fn circular_gradient_in_editable_table_reports_the_same_loss_as_a_shape() {
    use ro_slides::shapes::{Gradient, GradientKind, Stop};
    let mut deck = sample();
    let focus = [25000, 75000, 75000, 25000];
    let cell = &mut deck.slides[0].shapes[2].table.as_mut().unwrap().rows[0].cells[0];
    let stops = vec![
        Stop {
            at: 0,
            color: Color::rgb([21, 45, 87]),
        },
        Stop {
            at: 100000,
            color: Color::rgb([195, 98, 23]),
        },
    ];
    cell.fill = Some(Fill::Gradient(Gradient {
        kind: GradientKind::Circle { focus },
        stops: stops.clone(),
        turns: true,
    }));
    let limits = Limits::default();
    let (bytes, notes) = write(&deck, &|_| None, &limits).unwrap();
    let root = ro_compound::open(&bytes, &limits).unwrap();
    let copy = read(&root, &[]).unwrap().deck;
    let table = copy.slides[0].shapes[2].table.as_ref().unwrap();
    assert_eq!(table.plain(), [["один", "два"]]);
    let Some(Fill::Gradient(gradient)) = &table.rows[0].cells[0].fill else {
        panic!()
    };
    assert_eq!(gradient.kind, GradientKind::Rectangle { focus });
    assert_eq!(gradient.stops, stops);
    assert!(
        notes
            .iter()
            .any(|note| note.get(ro_i18n::Language::Russian).contains("круговой"))
    );
}

fn vertical_merge() -> Presentation {
    let mut deck = sample();
    let shape = &mut deck.slides[0].shapes[2];
    let table = shape.table.as_mut().unwrap();
    for cell in &mut table.rows[0].cells {
        cell.span = (1, 2);
    }
    let mut hidden = Cell::new("");
    hidden.span = (1, 0);
    hidden.is_covered = true;
    table.rows.push(Row {
        height: 457_200,
        cells: vec![hidden; 2],
        ..Default::default()
    });
    table.rows.push(Row {
        height: 685_800,
        cells: vec![Cell::new("три"), Cell::new("четыре")],
        ..Default::default()
    });
    shape.frame.height = table.rows.iter().map(|row| row.height).sum();
    deck
}

#[test]
fn vertical_merges_keep_the_covered_row_and_its_height() {
    use ro_slides::{SlidesSession, TextPlace};
    let deck = vertical_merge();
    let copy = again(&deck);
    let slide = &copy.slides[0];
    let shape = &slide.shapes[2];
    assert_eq!(shape.kind, ShapeKind::Table);
    let edit = copy
        .set_text(
            TextPlace {
                slide: slide.id,
                shape: shape.id,
                cell: Some((2, 0)),
            },
            "итог",
        )
        .unwrap();
    let mut session = SlidesSession::new(copy.clone());
    session.commit(edit).unwrap();
    assert!(session.undo());
    assert_eq!(session.model(), &copy);
    assert!(session.redo());
    let saved = again(session.model());
    let table = saved.slides[0].shapes[2].table.as_ref().unwrap();
    assert_eq!(
        table.rows.iter().map(|row| row.height).collect::<Vec<_>>(),
        [914400, 457200, 685800]
    );
    assert!(table.rows[0].cells.iter().all(|cell| cell.span == (1, 2)));
    assert!(table.rows[1].cells.iter().all(|cell| cell.is_covered));
    assert_eq!(
        table.plain(),
        [["один", "два"], ["", ""], ["итог", "четыре"]]
    );
}

#[test]
fn a_hidden_row_needs_correct_total_and_visible_boundaries_in_one_unit() {
    let limits = Limits::default();
    let (bytes, _) = write(&vertical_merge(), &|_| None, &limits).unwrap();
    let mut root = ro_compound::open(&bytes, &limits).unwrap();
    let original = root.stream("PowerPoint Document").unwrap().to_vec();
    let pattern = [0xA0, 0xC3, 18, 0, 0, 0, 3, 0, 3, 0, 4, 0];
    let start = original
        .windows(pattern.len())
        .position(|candidate| candidate == pattern)
        .unwrap()
        + pattern.len();
    for (heights, valid) in [
        ([914400i32, 457200, 685800], true),
        ([576, 289, 432], false),
        ([576, 287, 433], false),
        ([576, 0, 720], false),
        ([576, 457200, 432], false),
    ] {
        let mut stream = original.clone();
        for (i, h) in heights.into_iter().enumerate() {
            let at = start + i * 4;
            stream[at..at + 4].copy_from_slice(&h.to_le_bytes());
        }
        root.set_stream("PowerPoint Document", stream);
        let loaded = read(&root, &[]).unwrap();
        let shape = &loaded.deck.slides[0].shapes[2];
        assert_eq!(shape.table.is_some(), valid, "{heights:?}");
        if !valid {
            assert!(
                loaded
                    .notices
                    .iter()
                    .any(|message| message.english.contains("groups of shapes"))
            );
            let group = shape.group.as_ref().unwrap();
            assert_eq!(group.shapes[2].plain_text(), "три");
        }
    }
}

#[test]
fn warn_that_other_editors_can_collapse_a_fully_covered_row() {
    let notices = |deck: &Presentation| write(deck, &|_| None, &Limits::default()).unwrap().1;
    let warns = |deck: &Presentation| {
        notices(deck).iter().any(|message| {
            message.english.contains("fully covered") && message.english.contains("groups")
        })
    };
    assert!(warns(&vertical_merge()));
    assert!(!warns(&sample()));
}
