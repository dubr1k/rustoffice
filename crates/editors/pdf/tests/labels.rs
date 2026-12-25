//! Диапазон, формат и единая отмена добавления колонтитулов.

use ro_pdf::{AnnotationKind, Document, Numbering, Page, PageLabel, PdfSession, Rect};

#[test]
fn numbering_has_distinct_case_and_no_truncation() {
    for (numbering, first, text) in [
        (Numbering::RomanUpper, 1989, "MCMXC"),
        (Numbering::RomanLower, 3998, "mmmcmxcix"),
        (Numbering::LettersUpper, 26, "AA"),
        (Numbering::LettersLower, 702, "aaa"),
        (Numbering::Decimal, 99, "100"),
    ] {
        let label = PageLabel {
            numbering,
            start: first,
            ..PageLabel::default()
        };
        assert_eq!(label.text(1).unwrap(), text);
    }
    let bates = PageLabel {
        prefix: "Дело-".into(),
        start: 0,
        digits: 3,
        suffix: "/А".into(),
        ..PageLabel::default()
    };
    assert_eq!(bates.text(0).unwrap(), "Дело-000/А");
    assert_eq!(bates.text(1234).unwrap(), "Дело-1234/А");
    let constant = PageLabel {
        numbering: Numbering::None,
        prefix: "Копия".into(),
        ..PageLabel::default()
    };
    assert_eq!(constant.text(15).unwrap(), "Копия");
}

fn document() -> Document {
    Document {
        pages: vec![
            Page::blank(300., 400.),
            Page::blank(400., 300.),
            Page::blank(300., 420.),
        ],
        lane: ro_session::Lane::new(1).unwrap(),
        ..Document::default()
    }
}

#[test]
fn each_page_has_its_own_text_box_but_undo_is_shared() {
    let mut session = PdfSession::new(document());
    let note = session
        .model()
        .annotate(
            1,
            AnnotationKind::Note,
            Rect::new(10., 50., 20., 20.),
            "Проверить",
            "",
        )
        .unwrap();
    session.commit(note).unwrap();
    let before = session.model().clone();
    let label = PageLabel {
        start: 9,
        digits: 3,
        ..PageLabel::default()
    };
    let edit = before.add_page_labels(1..3, &label).unwrap();
    session.commit(edit).unwrap();
    let pages = &session.model().pages;
    assert!(pages[0].annotations.is_empty());
    assert_eq!(pages[1].annotations[0], before.pages[1].annotations[0]);
    assert_ne!(pages[1].annotations[0].id, pages[1].annotations[1].id);
    assert_ne!(pages[1].annotations[1].id, pages[2].annotations[0].id);
    for (page, expected) in [(&pages[1], "009"), (&pages[2], "010")] {
        let mark = page.annotations.last().unwrap();
        assert_eq!(mark.kind, AnnotationKind::TextBox);
        assert!(mark.has_free_text());
        assert_eq!(mark.contents, expected);
        assert!(before.lane.owns(mark.id.0));
        assert!((mark.rect.x * 2. + mark.rect.width - page.width).abs() < 0.1);
        assert!((page.height - mark.rect.bottom() - 18.).abs() < 0.1);
    }
    let after = session.model().clone();
    assert!(session.undo());
    assert_eq!(session.model(), &before);
    assert!(session.redo());
    assert_eq!(session.model(), &after);
}

#[test]
fn invalid_last_number_or_small_last_page_rejects_the_whole_transaction() {
    let mut document = document();
    for (numbering, start, digits) in [
        (Numbering::RomanLower, 3999, 1),
        (Numbering::LettersUpper, 0, 1),
        (Numbering::Decimal, u32::MAX, 1),
        (Numbering::Decimal, 1, 0),
        (Numbering::Decimal, 1, 11),
        (Numbering::None, 1, 1),
    ] {
        let label = PageLabel {
            numbering,
            start,
            digits,
            ..PageLabel::default()
        };
        assert!(document.add_page_labels(1..3, &label).is_err());
    }
    let label = PageLabel::default();
    assert!(document.add_page_labels(1..1, &label).is_err());
    assert!(document.add_page_labels(0..4, &label).is_err());
    document.pages[2] = Page::blank(3., 3.);
    assert!(document.add_page_labels(0..3, &label).is_err());
    assert!(document.add_page_labels(0..2, &label).is_ok());
}

#[test]
fn label_margins_follow_the_visible_edges_of_every_page() {
    use std::fmt::Alignment;
    for align in [Alignment::Left, Alignment::Center, Alignment::Right] {
        for top in [true, false] {
            let mut session = PdfSession::new(document());
            let label = PageLabel {
                align,
                top,
                start: 9,
                edge_margin: Some(12.5),
                side_margin: (align != Alignment::Center).then_some(24.25),
                ..PageLabel::default()
            };
            let edit = session.model().add_page_labels(0..3, &label).unwrap();
            session.commit(edit).unwrap();
            for page in &session.model().pages {
                let rect = page.annotations[0].rect;
                let edge = if top {
                    rect.y
                } else {
                    page.height - rect.bottom()
                };
                assert!((edge - 12.5).abs() < 0.01);
                let x = match align {
                    Alignment::Left => 24.25,
                    Alignment::Center => (page.width - rect.width) / 2.0,
                    Alignment::Right => page.width - rect.width - 24.25,
                };
                assert!((rect.x - x).abs() < 0.01);
            }
            assert!(session.undo());
            assert!(
                session
                    .model()
                    .pages
                    .iter()
                    .all(|page| page.annotations.is_empty())
            );
        }
    }
}

#[test]
fn explicit_margins_must_fit_the_whole_range_without_clamping() {
    use std::fmt::Alignment;
    let document = document();
    for label in [
        PageLabel {
            edge_margin: Some(f32::NAN),
            ..PageLabel::default()
        },
        PageLabel {
            edge_margin: Some(-1.0),
            ..PageLabel::default()
        },
        PageLabel {
            align: Alignment::Left,
            side_margin: Some(f32::INFINITY),
            ..PageLabel::default()
        },
        PageLabel {
            side_margin: Some(10.0),
            ..PageLabel::default()
        },
        PageLabel {
            align: Alignment::Right,
            side_margin: Some(320.0),
            ..PageLabel::default()
        },
    ] {
        assert!(document.add_page_labels(0..3, &label).is_err());
    }
    let label = PageLabel {
        edge_margin: Some(300.0),
        ..PageLabel::default()
    };
    assert!(document.add_page_labels(0..1, &label).is_ok());
    assert!(document.add_page_labels(0..2, &label).is_err());
    let mut small = document;
    small.pages[0] = Page::blank(30.0, 30.0);
    assert!(small.add_page_labels(0..1, &PageLabel::default()).is_ok());
    let explicit = PageLabel {
        edge_margin: Some(18.0),
        ..PageLabel::default()
    };
    assert!(small.add_page_labels(0..1, &explicit).is_err());
}

#[test]
fn renumber_preserves_other_marks_and_ids_and_is_one_undo() {
    let mut session = PdfSession::new(document());
    let mut label = PageLabel {
        prefix: "Лист ".into(),
        numbering: Numbering::RomanUpper,
        start: 8,
        align: std::fmt::Alignment::Right,
        ..PageLabel::default()
    };
    session
        .commit(session.model().add_page_labels(0..3, &label).unwrap())
        .unwrap();
    let note = session
        .model()
        .annotate(
            0,
            AnnotationKind::TextBox,
            Rect::new(20., 40., 110., 40.),
            "Лист VIII",
            "",
        )
        .unwrap();
    session.commit(note).unwrap();
    session
        .commit(session.model().move_pages(0..1, 2).unwrap())
        .unwrap();
    let before = session.model().clone();
    assert_eq!(before.pages[2].annotations[0].contents, "Лист VIII");
    label.renumber = true;
    session
        .commit(before.add_page_labels(0..3, &label).unwrap())
        .unwrap();
    let after = session.model().clone();
    for (offset, page) in after.pages.iter().enumerate() {
        let mark = &page.annotations[0];
        let old = &before.pages[offset].annotations;
        assert_eq!(mark.id, old[0].id);
        assert_eq!(mark.contents, label.text(offset).unwrap());
        assert_eq!(page.annotations[1..], old[1..]);
        assert!((mark.rect.right() + 18. - page.width).abs() < 0.02);
    }
    assert!(
        after
            .add_page_labels(0..3, &label)
            .unwrap()
            .operations
            .is_empty()
    );
    assert!(session.undo());
    assert_eq!(session.model(), &before);
    assert!(session.redo());
    assert_eq!(session.model(), &after);
}

#[test]
fn incomplete_ambiguous_moved_or_untagged_numbers_fail_closed() {
    let mut session = PdfSession::new(document());
    let mut label = PageLabel::default();
    session
        .commit(session.model().add_page_labels(0..3, &label).unwrap())
        .unwrap();
    session
        .commit(session.model().move_pages(0..1, 1).unwrap())
        .unwrap();
    let before = session.model().clone();
    label.renumber = true;
    assert!(before.add_page_labels(0..1, &label).is_err());
    let wrong = PageLabel {
        top: true,
        ..label.clone()
    };
    assert!(before.add_page_labels(0..3, &wrong).is_err());
    let plain = PageLabel {
        numbering: Numbering::None,
        prefix: "3".into(),
        ..label.clone()
    };
    assert!(before.add_page_labels(0..3, &plain).is_err());
    for variant in 0..7 {
        let mut damaged = before.clone();
        let other = damaged.pages[0].annotations[0].clone();
        let marks = &mut damaged.pages[2].annotations;
        match variant {
            0 => marks.clear(),
            1 => marks.push(marks[0].clone()),
            2 => {
                marks[0].contents = other.contents;
                marks[0].body = other.body;
            }
            3 => marks[0].rect.y -= 2.,
            4 => marks[0].contents = "Чужой текст".into(),
            _ => {
                // Та же строка, кегль и точная позиция у обычной надписи.
                if variant == 6 {
                    marks.push(marks[0].clone());
                }
                let ro_pdf::Body::Text(style) = &mut marks[0].body else {
                    panic!()
                };
                style.page_number = None;
            }
        }
        assert!(damaged.add_page_labels(0..3, &label).is_err(), "{variant}");
    }
    let id = before.pages[2].annotations[0].id;
    session
        .commit(before.set_contents(2, id, "Новый текст").unwrap())
        .unwrap();
    session
        .commit(session.model().set_contents(2, id, "3").unwrap())
        .unwrap();
    assert!(session.model().add_page_labels(0..3, &label).is_err());
}
