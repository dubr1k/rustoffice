//! Секции: слайд всегда лежит ровно в одной, отмена возвращает прежний состав.

use std::collections::{BTreeSet, HashMap};

use ro_slides::{EditError, Presentation, Slide, SlideId, SlidesSession, SlidesTransaction};

const REST: &str = "Секция по умолчанию";

fn deck(count: u32) -> Presentation {
    let slides = (0..count).map(|at| Slide {
        id: SlideId(256 + at),
        ..Slide::default()
    });
    Presentation {
        slides: slides.collect(),
        ..Presentation::default()
    }
}

/// Секции вида `Итоги: 256 257`.
fn show(deck: &Presentation) -> Vec<String> {
    let all = deck.sections.iter().enumerate();
    all.map(|(index, section)| {
        let slides = &deck.slides[deck.section_range(index).unwrap()];
        let ids: Vec<String> = slides.iter().map(|slide| slide.id.0.to_string()).collect();
        format!("{}: {}", section.name, ids.join(" "))
    })
    .collect()
}

fn run(
    session: &mut SlidesSession,
    edit: impl FnOnce(&Presentation) -> Result<SlidesTransaction, EditError>,
) {
    let edit = edit(session.model()).unwrap();
    session.commit(edit).unwrap();
}

#[test]
fn sections_are_created_renamed_moved_and_removed() {
    let mut session = SlidesSession::new(deck(5));
    let id = |number: u32| SlideId(number);
    run(&mut session, |deck| {
        deck.add_section(id(258), " Итоги\n года ", REST)
    });
    assert_eq!(
        show(session.model()),
        ["Секция по умолчанию: 256 257", "Итоги года: 258 259 260"]
    );
    run(&mut session, |deck| {
        deck.add_section(id(260), "Планы", REST)
    });
    run(&mut session, |deck| deck.move_section(2, 0));
    let expected = [
        "Планы: 260",
        "Секция по умолчанию: 256 257",
        "Итоги года: 258 259",
    ];
    assert_eq!(show(session.model()), expected);
    run(&mut session, |deck| deck.rename_section(1, "Начало"));
    // Слайды удалённой секции достаются предыдущей, у первой — следующей.
    run(&mut session, |deck| deck.remove_section(2));
    assert_eq!(
        show(session.model()),
        ["Планы: 260", "Начало: 256 257 258 259"]
    );
    run(&mut session, |deck| deck.remove_section(0));
    assert_eq!(show(session.model()), ["Начало: 260 256 257 258 259"]);
    run(&mut session, |deck| deck.remove_section(0));
    assert!(session.model().sections.is_empty());
    assert_eq!(session.model().slides.len(), 5);
    let last = session.model().clone();
    while session.undo() {}
    assert_eq!(session.model(), &deck(5));
    while session.redo() {}
    assert_eq!(session.model(), &last);

    let deck = deck(1);
    let first = SlideId(256);
    assert_eq!(
        deck.add_section(first, " \n", REST).unwrap_err(),
        EditError::NoName
    );
    assert_eq!(
        deck.rename_section(0, "а").unwrap_err(),
        EditError::UnknownSection(1)
    );
    assert_eq!(
        deck.move_section(3, 0).unwrap_err(),
        EditError::UnknownSection(4)
    );
}

#[test]
fn slides_stay_in_their_sections() {
    let mut session = SlidesSession::new(deck(4));
    let id = |number: u32| SlideId(number);
    run(&mut session, |deck| deck.add_section(id(256), "А", REST));
    run(&mut session, |deck| deck.add_section(id(258), "Б", REST));
    let start = session.model().clone();
    let mut check = |edit: &dyn Fn(&Presentation) -> Result<SlidesTransaction, EditError>,
                     expected: [&str; 2]| {
        run(&mut session, edit);
        assert_eq!(show(session.model()), expected);
        assert!(session.undo());
        assert_eq!(session.model(), &start);
    };
    // Перенос внутри своей секции, в том числе на её край.
    check(
        &|deck| deck.move_slide(id(259), 2),
        ["А: 256 257", "Б: 259 258"],
    );
    check(
        &|deck| deck.move_slide(id(256), 1),
        ["А: 257 256", "Б: 258 259"],
    );
    // Перенос в чужую.
    check(
        &|deck| deck.move_slide(id(259), 1),
        ["А: 256 259 257", "Б: 258"],
    );
    check(
        &|deck| deck.move_slide(id(256), 3),
        ["А: 257", "Б: 258 259 256"],
    );
    // Граница принадлежит обеим секциям, решает явный выбор.
    check(
        &|deck| deck.move_slide_into(id(258), 2, 0),
        ["А: 256 257 258", "Б: 259"],
    );
    check(
        &|deck| deck.move_slide_into(id(256), 0, 1),
        ["А: 257", "Б: 256 258 259"],
    );
    check(
        &|deck| deck.duplicate_slide(id(257)),
        ["А: 256 257 260", "Б: 258 259"],
    );
    check(&|deck| deck.remove_slide(id(258)), ["А: 256 257", "Б: 259"]);
    check(
        &|deck| deck.add_slide(None, ro_slides::LayoutId(0)),
        ["А: 260 256 257", "Б: 258 259"],
    );
}

#[test]
fn emptied_section_can_be_filled_again() {
    let mut session = SlidesSession::new(deck(2));
    run(&mut session, |deck| {
        deck.add_section(SlideId(257), "Б", "А")
    });
    run(&mut session, |deck| deck.move_slide(SlideId(257), 0));
    assert_eq!(show(session.model()), ["А: 257 256", "Б: "]);
    run(&mut session, |deck| {
        deck.move_slide_into(SlideId(257), 1, 1)
    });
    assert_eq!(show(session.model()), ["А: 256", "Б: 257"]);
    run(&mut session, |deck| deck.remove_slide(SlideId(256)));
    run(&mut session, |deck| deck.remove_slide(SlideId(257)));
    assert_eq!(show(session.model()), ["А: ", "Б: "]);
    run(&mut session, |deck| {
        deck.add_slide(None, ro_slides::LayoutId(0))
    });
    assert_eq!(show(session.model()), ["А: 256", "Б: "]);
}

#[test]
fn random_edits_keep_every_slide_in_one_section() {
    let mut state = 0x2026_1221_u64;
    let mut random = move |limit: usize| {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state % limit.max(1) as u64) as usize
    };
    for _ in 0..200 {
        let before = deck(random(7) as u32);
        let mut session = SlidesSession::new(before.clone());
        for step in 0..25 {
            let deck = session.model();
            let homes = |deck: &Presentation| -> HashMap<SlideId, String> {
                let all = deck.slides.iter().enumerate();
                all.filter_map(|(at, slide)| {
                    let section = deck.section_of(at)?;
                    Some((slide.id, deck.sections[section].id.clone()))
                })
                .collect()
            };
            let known = homes(deck);
            let slide = deck
                .slides
                .get(random(deck.slides.len()))
                .map(|slide| slide.id);
            let id = slide.unwrap_or_default();
            let section = random(deck.sections.len());
            let kind = random(9);
            let edit = match kind {
                0 => deck.add_slide(slide, ro_slides::LayoutId(0)),
                1 => deck.duplicate_slide(id),
                2 => deck.remove_slide(id),
                3 | 4 => deck.move_slide(id, random(deck.slides.len())),
                5 => deck.move_slide_into(id, random(9), section),
                6 => deck.move_section(section, random(deck.sections.len())),
                7 => deck.remove_section(section),
                _ => deck.add_section(id, &format!("Секция {step}"), REST),
            };
            // Пустая презентация и отсутствие секций — законный отказ.
            let Ok(edit) = edit else { continue };
            session.commit(edit).unwrap();
            let deck = session.model();
            let now = homes(deck);
            let total: usize = deck.sections.iter().map(|section| section.count).sum();
            assert!(deck.sections.is_empty() || total == deck.slides.len());
            let ids: BTreeSet<&String> = deck.sections.iter().map(|known| &known.id).collect();
            assert_eq!(ids.len(), deck.sections.len());
            if kind < 7 {
                let moved = |other: &&SlideId| **other != id || kind == 6;
                for other in known.keys().filter(moved) {
                    assert_eq!(now.get(other), known.get(other), "правка {kind}");
                }
            }
        }
        let after = session.model().clone();
        while session.undo() {}
        assert_eq!(session.model(), &before);
        while session.redo() {}
        assert_eq!(session.model(), &after);
    }
}

#[test]
fn transfer_every_subset_across_every_gap_and_undo() {
    for bits in 1..32 {
        let indices: BTreeSet<_> = (0..5).filter(|at| bits & (1 << at) != 0).collect();
        for slot in 0..=5 {
            let start = deck(5);
            let mut session = SlidesSession::new(start.clone());
            let mut expected = Vec::new();
            for at in 0..=5 {
                if at == slot {
                    expected.extend(indices.iter().map(|&i| start.slides[i].id));
                }
                if at < 5 && !indices.contains(&at) {
                    expected.push(start.slides[at].id);
                }
            }
            let edit = start.transfer_slides(&indices, slot, None, false).unwrap();
            let ids = |deck: &Presentation| deck.slides.iter().map(|s| s.id).collect::<Vec<_>>();
            if edit.operations.is_empty() {
                assert_eq!(ids(&start), expected);
                continue;
            }
            session.commit(edit).unwrap();
            assert_eq!(ids(session.model()), expected);
            assert!(session.undo());
            assert_eq!(*session.model(), start);
            assert!(session.redo());
            assert_eq!(ids(session.model()), expected);
        }
    }
}

#[test]
fn group_drop_into_empty_section_and_invalid_targets() {
    let mut session = SlidesSession::new(deck(4));
    run(&mut session, |d| d.add_section(SlideId(259), "Б", "А"));
    run(&mut session, |d| d.remove_slide(SlideId(259)));
    let before = session.model().clone();
    let group = BTreeSet::from([0, 2]);
    run(&mut session, |d| {
        d.transfer_slides(&group, 0, Some(1), false)
    });
    assert_eq!(show(session.model()), ["А: 257", "Б: 256 258"]);
    session.undo();
    assert_eq!(session.model(), &before);
    run(&mut session, |d| {
        d.transfer_slides(&group, 0, Some(1), true)
    });
    assert_eq!(show(session.model()), ["А: 256 257 258", "Б: 259 260"]);
    session.undo();
    assert_eq!(session.model(), &before);
    assert!(before.transfer_slides(&group, 4, None, false).is_err());
    assert!(before.transfer_slides(&group, 0, Some(2), true).is_err());
    assert!(
        before
            .transfer_slides(&BTreeSet::from([3]), 0, None, false)
            .is_err()
    );
}

#[test]
fn paste_sections_across_decks_keeps_boundaries_and_partial_groups() {
    let mut source = SlidesSession::new(deck(6));
    run(&mut source, |d| {
        d.add_section(SlideId(259), "Сводка", "Сводка")
    });
    let clip = source.model().clip_slides([5, 2, 0], &|_| None).unwrap();
    let mut dest = SlidesSession::new(deck(3));
    run(&mut dest, |d| d.add_section(SlideId(256), "Сводка", REST));
    let before = dest.model().clone();
    run(&mut dest, |d| {
        d.paste_clip(Some(SlideId(256)), &clip, false)
    });
    assert_eq!(
        show(dest.model()),
        [
            "Сводка: 256",
            "Сводка: 259 260",
            "Сводка: 261",
            "Сводка: 257 258"
        ]
    );
    let ids = dest
        .model()
        .sections
        .iter()
        .map(|s| &s.id)
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 4);
    assert_eq!(dest.model().sections[0].id, before.sections[0].id);
    let after = dest.model().clone();
    assert!(dest.undo());
    assert_eq!(*dest.model(), before);
    assert!(dest.redo());
    assert_eq!(*dest.model(), after);
    // В своём документе копии по-прежнему входят в секцию места вставки.
    run(&mut source, |d| {
        d.paste_clip(Some(SlideId(256)), &clip, true)
    });
    assert_eq!(source.model().sections.len(), 2);
    assert_eq!(source.model().sections[0].count, 6);
}

#[test]
fn paste_sections_handles_empty_deck_and_localized_default() {
    let mut source = SlidesSession::new(deck(2));
    run(&mut source, |d| d.add_section(SlideId(257), "Б", "А"));
    let clip = source.model().clip_slides([0, 1], &|_| None).unwrap();
    let mut dest = SlidesSession::new(deck(0));
    run(&mut dest, |d| {
        d.paste_with_default(None, &clip, false, "Было")
    });
    assert_eq!(show(dest.model()), ["А: 256", "Б: 257"]);
    let mut dest = SlidesSession::new(deck(2));
    run(&mut dest, |d| {
        d.paste_with_default(Some(SlideId(256)), &clip, false, "Было")
    });
    assert_eq!(
        show(dest.model()),
        ["Было: 256", "А: 258", "Б: 259", "Было: 257"]
    );
    run(&mut dest, |d| {
        d.paste_with_default(None, &clip, false, "Было")
    });
    assert_eq!(dest.model().sections.len(), 6);
    let ids = dest
        .model()
        .sections
        .iter()
        .map(|s| &s.id)
        .collect::<BTreeSet<_>>();
    assert_eq!(ids.len(), 6);
}
