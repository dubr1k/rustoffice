//! Один показ, два слайда с надписями и заметками.

use ro_slides::{Presentation, TextParagraph};

use super::{contents, link, message, open};
use crate::{Content, IworkError, Original, ids};

fn deck(shared: bool) -> (Original, Box<Presentation>) {
    let document = message(|own| own.bytes(2, &link(2)));
    let tree = message(|own| {
        own.bytes(2, &link(10));
        own.bytes(2, &link(20));
    });
    let show = message(|own| {
        own.bytes(3, &tree);
        own.number(100, 34);
    });
    let mut objects = vec![(1, ids::DOCUMENT, document), (2, ids::SHOW, show)];
    let tile = message(|own| own.bytes(1, &message(|own| own.bytes(2, &link(32)))));
    let store = message(|own| {
        own.bytes(3, &tile);
        own.bytes(4, &link(33));
        own.bytes(13, &link(34));
    });
    let model = message(|own| {
        own.bytes(4, &store);
        own.number(6, 2);
        own.number(7, 2);
    });
    let table_point = message(|own| {
        own.raw(&[13]);
        own.raw(&82_f32.to_le_bytes());
        own.raw(&[21]);
        own.raw(&116_f32.to_le_bytes());
        own.number(100, 19);
    });
    let bounds = message(|own| own.bytes(1, &table_point));
    let drawable = message(|own| own.bytes(1, &bounds));
    let info = message(|own| {
        own.bytes(1, &drawable);
        own.bytes(2, &link(31));
    });
    let merged = message(|own| {
        own.bytes(1, &link(0));
        own.bytes(2, &link((2 << 16) | 1));
    });
    objects.extend([
        (30, ids::TABLE_INFO, info),
        (31, ids::TABLE_MODEL, model),
        (32, ids::TILE, vec![]),
        (33, ids::DATA_LIST, link(1)),
        (34, ids::MERGE_MAP, message(|own| own.bytes(1, &merged))),
    ]);
    for id in [10, 20] {
        let node = message(|own| {
            own.bytes(2, &link(id + 1));
            own.number(100, 29);
        });
        let slide = message(|own| {
            own.bytes(7, &link(id + 4));
            own.bytes(7, &link(id + 6));
            own.bytes(27, &link(id + 2));
            if id == 10 {
                own.bytes(7, &link(30));
                let transition = message(|own| own.bytes(2, b"dissolve"));
                own.bytes(4, &message(|own| own.bytes(2, &transition)));
            }
        });
        let note = message(|own| own.bytes(1, &link(if shared { 13 } else { id + 3 })));
        let notes = message(|own| own.bytes(3, format!("Заметка {id}").as_bytes()));
        let point = message(|own| {
            own.raw(&[13]);
            own.raw(&10_f32.to_le_bytes());
            own.raw(&[17]);
            own.raw(&30_f64.to_le_bytes());
            own.number(100, 73);
        });
        let bounds = message(|own| own.bytes(1, &point));
        let drawable = message(|own| own.bytes(1, &bounds));
        let figure = message(|own| own.bytes(1, &drawable));
        let shape = |storage| {
            message(|own| {
                own.bytes(1, &figure);
                own.bytes(4, &link(storage));
            })
        };
        let text = message(|own| own.bytes(3, "Привет".as_bytes()));
        let other = message(|own| own.bytes(3, "Вторая".as_bytes()));
        objects.extend([
            (id, ids::SLIDE_NODE, node),
            (id + 1, ids::SLIDES[0], slide),
            (id + 2, ids::NOTE, note),
            (id + 3, ids::STORAGES[0], notes),
            (id + 4, ids::TEXT_SHAPE, shape(id + 5)),
            (id + 5, ids::STORAGES[0], text),
            (id + 6, ids::TEXT_SHAPE, shape(id + 7)),
            (id + 7, ids::STORAGES[0], other),
        ]);
    }
    let (_, original, content) = open(&objects);
    let Content::Deck(before) = content else {
        panic!("это презентация Keynote");
    };
    (original, before)
}

#[test]
fn title_position_notes_and_show_options_survive_a_copy() {
    let (original, before) = deck(false);
    let mut after = (*before).clone();
    after.show_options.loops = true;
    let slide = &mut after.slides[1];
    slide.hidden = true;
    slide.notes = "🎯 Цель\nВторой абзац".into();
    let shape = &mut slide.shapes[0];
    shape.frame = shape.frame.offset(-12_700, 25_400);
    shape.text = Some(vec![TextParagraph::plain("Слайды 🎉")]);
    let (bytes, _) = original.write_deck(&before, &after).unwrap();
    let Content::Deck(read) = contents(&bytes) else {
        panic!("это презентация Keynote")
    };
    assert!(read.show_options.loops);
    assert_eq!(read.slides[0], before.slides[0]);
    assert!(read.slides[1].hidden);
    assert_eq!(read.slides[1].notes, after.slides[1].notes);
    assert_eq!(
        read.slides[1].shapes[0].frame,
        after.slides[1].shapes[0].frame
    );
    assert_eq!(read.slides[1].shapes[1], before.slides[1].shapes[1]);
    let copy = Original::open(
        bytes.into(),
        ro_codecs::Limits::default(),
        ro_i18n::Language::English,
    )
    .unwrap();
    let field = |id| copy.file.object(id).unwrap().message;
    assert_eq!(field(2).number(100), Some(34));
    assert_eq!(field(20).number(100), Some(29));
    assert_eq!(field(20).flag(14), Some(true));
    let point = field(24).path(&[1, 1, 1, 1]).unwrap();
    assert_eq!(point.number(100), Some(73));
    assert_eq!((point.float(1), point.float(2)), (Some(9.), Some(32.)));
    assert_eq!(field(25).text(3).as_deref(), Some("Слайды 🎉"));
    let (bytes, _) = copy.write_deck(&read, &before).unwrap();
    let Content::Deck(read) = contents(&bytes) else {
        panic!()
    };
    assert_eq!(read.slides, before.slides);
    assert!(!read.show_options.loops);
}

#[test]
fn structural_changes_cannot_affect_another_shape_or_slide() {
    let (original, before) = deck(false);
    for change in 0..6 {
        let mut after = (*before).clone();
        match change {
            0 => {
                after.slides.remove(0);
            }
            1 => after.slides.swap(0, 1),
            2 => after.slides[0].shapes.swap(0, 1),
            3 => {
                after.slides[1].shapes.remove(0);
            }
            4 => after.slides[1].id = after.slides[0].id,
            _ => after.slides[0].shapes[1].id = after.slides[0].shapes[0].id,
        }
        after.slides[0].notes = "новая".into();
        assert_eq!(
            original.write_deck(&before, &after).unwrap_err(),
            IworkError::Structure
        );
    }
    let mut wrong = (*before).clone();
    wrong.slides.swap(0, 1);
    assert!(original.write_deck(&wrong, &wrong).is_err());
}

#[test]
fn shared_notes_are_not_overwritten_on_both_slides() {
    let (original, before) = deck(true);
    let mut after = (*before).clone();
    after.slides[0].notes = "Правка первой заметки".into();
    assert!(original.write_deck(&before, &after).is_err());
}

#[test]
fn edits_keep_the_table_grid_and_merged_owner() {
    let (original, before) = deck(false);
    let mut after = (*before).clone();
    let table = after.slides[0].shapes[2].table.as_mut().unwrap();
    assert!(table.rows[0].cells[1].is_covered);
    table.rows[0].cells[0].text = vec![TextParagraph::plain("Сумма")];
    let (bytes, _) = original.write_deck(&before, &after).unwrap();
    let Content::Deck(read) = contents(&bytes) else {
        panic!()
    };
    let table = read.slides[0].shapes[2].table.as_ref().unwrap();
    assert_eq!(table.rows[0].cells[0].text[0].runs[0].text, "Сумма");
    assert_eq!(table.rows[0].cells[0].span, (2, 1));
    for change in 0..4 {
        let mut after = after.clone();
        let table = after.slides[0].shapes[2].table.as_mut().unwrap();
        match change {
            0 => table.rows[0].cells[1].text = vec![TextParagraph::plain("Чужая")],
            1 => {
                table.rows[1].cells.pop();
            }
            2 => table.rows[1].cells.push(ro_slides::Cell::new("Лишняя")),
            _ => table.rows[0].cells[0].span = (1, 1),
        }
        assert!(original.write_deck(&before, &after).is_err());
    }
}

#[test]
fn an_unrepresentable_frame_or_show_option_refuses_the_copy() {
    let (original, before) = deck(false);
    let mut after = (*before).clone();
    after.slides[0].shapes[0].frame.x = i64::MAX;
    assert_eq!(
        original.write_deck(&before, &after).unwrap_err(),
        IworkError::UnsupportedEdit
    );
    let mut after = (*before).clone();
    after.show_options.uses_timings = !after.show_options.uses_timings;
    assert_eq!(
        original.write_deck(&before, &after).unwrap_err(),
        IworkError::UnsupportedEdit
    );
}

#[test]
fn transition_timing_and_effect_changes_refuse_the_entire_copy() {
    let (original, before) = deck(false);
    assert!(before.slides[0].transition.is_some());
    for edit in 0..4 {
        let mut after = (*before).clone();
        after.slides[1].notes = "Изменение заметки тоже не должно записаться".into();
        let slide = &mut after.slides[0];
        match edit {
            0 => slide.transition = None,
            1 => slide.transition.as_mut().unwrap().after = Some(2_000),
            2 => slide.effects.push(ro_slides::Effect {
                shape: slide.shapes[0].id,
                ..Default::default()
            }),
            _ => {
                after.slides[1].transition = Some(ro_slides::Transition {
                    kind: Some(ro_slides::TransitionKind::Morph),
                    ..Default::default()
                })
            }
        }
        assert_eq!(
            original.write_deck(&before, &after).unwrap_err(),
            IworkError::KeynotePlayback,
            "edit {edit}"
        );
    }
}

#[test]
fn non_text_edits_cannot_disappear_in_a_keynote_copy() {
    let (original, before) = deck(false);
    for edit in 0..11 {
        let mut after = (*before).clone();
        let slide = &mut after.slides[0];
        match edit {
            0 => after.width += 1,
            1 => after
                .properties
                .custom
                .push(("Объект".into(), "Проект".into())),
            2 => slide.shows_master = !slide.shows_master,
            3 => slide.comments.push(ro_slides::Comment::default()),
            4 => slide.shapes[0].description = "Новое описание".into(),
            5 => slide.shapes[0].link = Some(ro_slides::Link::Next),
            6 => {
                slide.shapes[0].text.as_mut().unwrap()[0].runs[0].link = Some(ro_slides::Link::Last)
            }
            7 => slide.shapes[2].table.as_mut().unwrap().widths[0] += 1,
            8 => slide.shapes[2].table.as_mut().unwrap().rows[1].height += 1,
            9 => slide.shapes[0].text.as_mut().unwrap()[0].runs[0].style.bold = Some(true),
            _ => slide.shapes[0].resource = Some("new.png".into()),
        }
        assert!(original.write_deck(&before, &after).is_err(), "edit {edit}");
    }
}

#[test]
fn repeated_nodes_and_cycles_cannot_alias_slide_edits() {
    for nested in [true, false] {
        let tree = message(|own| {
            if nested {
                own.bytes(1, &link(10));
            } else {
                own.bytes(2, &link(10));
                own.bytes(2, &link(10));
            }
        });
        let node = message(|own| {
            own.bytes(1, &link(10));
            own.bytes(2, &link(11));
        });
        let bytes = crate::file::sample(&[
            (1, ids::DOCUMENT, message(|own| own.bytes(2, &link(2)))),
            (2, ids::SHOW, message(|own| own.bytes(3, &tree))),
            (10, ids::SLIDE_NODE, node),
            (11, ids::SLIDES[0], vec![]),
        ]);
        assert_eq!(
            crate::read(
                bytes.into(),
                ro_codecs::Limits::default(),
                ro_i18n::Language::English
            )
            .err(),
            Some(IworkError::Damaged)
        );
    }
}

#[test]
fn moving_a_merged_table_and_editing_its_owner_survives_a_keynote_copy() {
    let (original, before) = deck(false);
    let mut after = (*before).clone();
    let shape = &mut after.slides[0].shapes[2];
    let old = shape.frame;
    shape.frame = old.offset(127_000, -254_000);
    let table = shape.table.as_mut().unwrap();
    table.rows[0].cells[0].text = vec![TextParagraph::plain("Сумма")];
    let (bytes, _) = original.write_deck(&before, &after).unwrap();
    let Content::Deck(read) = contents(&bytes) else {
        panic!()
    };
    let shape = &read.slides[0].shapes[2];
    assert_eq!(shape.frame, old.offset(127_000, -254_000));
    let table = shape.table.as_ref().unwrap();
    assert_eq!(table.rows[0].cells[0].text[0].runs[0].text, "Сумма");
    assert_eq!(table.rows[0].cells[0].span, (2, 1));
    assert!(table.rows[0].cells[1].is_covered);
    assert_eq!(read.slides[0].shapes[..2], before.slides[0].shapes[..2]);
    let copy = Original::open(
        bytes.into(),
        ro_codecs::Limits::default(),
        ro_i18n::Language::English,
    )
    .unwrap();
    let point = copy
        .file
        .object(30)
        .unwrap()
        .message
        .path(&[1, 1, 1])
        .unwrap();
    assert_eq!(point.number(100), Some(19));
    assert_eq!((point.float(1), point.float(2)), (Some(92.), Some(96.)));
    after.slides[0].shapes[2].frame.width += 12_700;
    assert_eq!(
        original.write_deck(&before, &after).unwrap_err(),
        IworkError::UnsupportedEdit
    );
}
