//! Групповой выбор в сортировщике и заголовки в боковой панели.

use super::*;

#[test]
fn shift_extends_and_shrinks_then_delete_is_one_edit() {
    let mut desk = sorter();
    let before = desk.session.model().clone();
    let depth = desk.session.undo_depth();
    desk.send(click(100.0, 80.0));
    desk.send(key(Key::End, Modifiers::SHIFT));
    assert_eq!(place(&desk), (258, true));
    desk.send(key(Key::ArrowLeft, Modifiers::SHIFT));
    assert_eq!(place(&desk), (257, true));
    assert_eq!(desk.session.undo_depth(), depth);
    desk.send(key(Key::Delete, NONE));
    assert_eq!(sections(&desk), ["Начало: ", "Итоги: 258"]);
    assert_eq!(desk.session.undo_depth(), depth + 1);
    desk.session.undo();
    assert_eq!(desk.session.model(), &before);
    desk.session.redo();
    assert_eq!(sections(&desk), ["Начало: ", "Итоги: 258"]);
}

#[test]
fn command_click_selects_disjoint_slides() {
    let mut desk = sorter();
    desk.stage.ctx.enable_accesskit();
    desk.send(click_with(100.0, 260.0, Modifiers::COMMAND));
    assert_eq!(place(&desk), (258, true));
    let tree = desk.stage.accessibility().unwrap();
    let mut selected: Vec<_> = tree
        .nodes
        .iter()
        .filter_map(|(_, node)| (node.is_selected() == Some(true)).then_some(node.label()?))
        .collect();
    selected.sort_unstable();
    assert_eq!(selected, ["Слайд 1. Отчёт за Июнь", "Слайд 3. "]);
    desk.send(key(Key::Backspace, NONE));
    assert_eq!(sections(&desk), ["Начало: 257", "Итоги: "]);
    desk.session.undo();
    assert_eq!(sections(&desk), ["Начало: 256 257", "Итоги: 258"]);
}

#[test]
fn shift_click_skips_collapsed_section() {
    let mut desk = sorter();
    let edit = desk
        .session
        .model()
        .add_section(SlideId(257), "Середина", "Начало")
        .unwrap();
    desk.session.commit(edit).unwrap();
    desk.session.select(Selection::slide(SlideId(256)));
    desk.send(Vec::new());
    let middle = desk.stage.find("Середина").unwrap().center().y;
    desk.send(click(32.0, middle));
    let last = desk.stage.find("Итоги").unwrap().bottom() + 50.0;
    desk.send(click_with(100.0, last, Modifiers::SHIFT));
    desk.send(key(Key::Delete, NONE));
    assert_eq!(sections(&desk), ["Начало: ", "Середина: 257", "Итоги: "]);
}

#[test]
fn collapse_clears_other_picks_and_read_only_blocks_delete() {
    let mut desk = sorter();
    desk.editable = false;
    desk.send(click_with(100.0, 260.0, Modifiers::SHIFT));
    desk.send(key(Key::Delete, NONE));
    assert_eq!(desk.session.model().slides.len(), 3);
    desk.editable = true;
    desk.send(click(32.0, 14.0));
    desk.send(key(Key::Delete, NONE));
    assert_eq!(sections(&desk), ["Начало: 256 257", "Итоги: "]);
}

#[test]
fn strip_shows_sections_and_offsets_the_hit_area() {
    let mut desk = sorter();
    desk.view.set_sorting(false, &mut desk.session);
    let mut stage = Stage::new(230.0, 500.0);
    let mut picked = Vec::new();
    for events in [Vec::new(), click(100.0, 270.0), click(100.0, 350.0)] {
        stage.frame(events, |ui| {
            let shown = desk.view.strip(
                ui,
                &mut desk.kit,
                &desk.session,
                &|_| None,
                true,
                &mut |_| {},
            );
            picked.extend(shown.picked);
        });
    }
    assert!(stage.text().contains("Начало"));
    assert!(stage.text().contains("Итоги"));
    assert_eq!(picked, [SlideId(258)]);
}

#[test]
fn strip_moves_a_group_into_the_section_under_the_pointer() {
    let mut desk = sorter();
    desk.view.set_sorting(false, &mut desk.session);
    let mut stage = Stage::new(230.0, 500.0);
    let mut transfers = Vec::new();
    let frames = [
        Vec::new(),
        click_with(100.0, 200.0, Modifiers::SHIFT),
        press(100.0, 80.0),
        drag(100.0, 200.0),
        drag(100.0, 480.0),
        release(100.0, 480.0),
    ];
    for events in frames {
        stage.frame(events, |ui| {
            let shown = desk.view.strip(
                ui,
                &mut desk.kit,
                &desk.session,
                &|_| None,
                true,
                &mut |_| {},
            );
            // Окно меняет выбор в конце кадра.
            if let Some(slide) = shown.picked {
                desk.session.select(Selection::slide(slide));
            }
            transfers.extend(shown.transfer);
        });
    }
    assert_eq!(transfers.len(), 1);
    let moved = &transfers[0];
    assert!(moved.slides.iter().eq(&[0, 1]));
    assert_eq!((moved.section, moved.is_copy), (Some(1), false));
}

#[test]
fn active_folded_slide_never_joins_command_click_or_select_all() {
    for all in [true, false] {
        let mut desk = sorter();
        desk.send(click(32.0, 14.0));
        if all {
            desk.view.select_visible_slides(&mut desk.session);
            desk.send(Vec::new());
        } else {
            desk.send(click_with(100.0, 100.0, Modifiers::COMMAND));
        }
        desk.send(key(Key::Delete, NONE));
        assert_eq!(sections(&desk), ["Начало: 256 257", "Итоги: "]);
    }
}

#[test]
fn toggle_off_escape_and_external_change_clear_group() {
    for reset in 0..3 {
        let mut desk = sorter();
        desk.send(click_with(100.0, 260.0, Modifiers::COMMAND));
        assert!(desk.view.has_multiple_slides());
        match reset {
            0 => desk.send(click_with(100.0, 260.0, Modifiers::COMMAND)),
            1 => desk.send(key(Key::Escape, NONE)),
            _ => {
                let edit = desk.session.model().move_section(0, 1).unwrap();
                desk.session.commit(edit).unwrap();
                desk.send(Vec::new());
            }
        }
        assert!(desk.view.is_sorting());
        assert!(!desk.view.has_multiple_slides());
    }
}

#[test]
fn drag_group_to_another_section_preserves_order_and_undo() {
    let mut desk = sorter();
    let before = desk.session.model().clone();
    desk.send(click_with(350.0, 80.0, Modifiers::SHIFT));
    assert!(desk.view.has_multiple_slides());
    pull_in_sorter(&mut desk, (100.0, 80.0), (450.0, 260.0));
    assert_eq!(sections(&desk), ["Начало: ", "Итоги: 258 256 257"]);
    desk.session.undo();
    assert_eq!(desk.session.model(), &before);
    desk.session.redo();
    assert_eq!(sections(&desk), ["Начало: ", "Итоги: 258 256 257"]);
}

#[test]
fn command_on_drop_copies_the_group_and_escape_cancels() {
    let mut desk = sorter();
    let before = desk.session.model().clone();
    desk.send(click_with(350.0, 80.0, Modifiers::SHIFT));
    for cancel in [true, false] {
        desk.send(press(100.0, 80.0));
        desk.send(drag(250.0, 170.0));
        desk.send(drag(450.0, 260.0));
        if cancel {
            desk.send(key(Key::Escape, NONE));
        }
        let mut events = release(450.0, 260.0);
        if let Event::PointerButton { modifiers, .. } = &mut events[0] {
            *modifiers = Modifiers::COMMAND;
        }
        desk.send(events);
        if cancel {
            assert_eq!(desk.session.model(), &before);
            assert!(desk.view.has_multiple_slides());
        }
    }
    assert_eq!(sections(&desk), ["Начало: 256 257", "Итоги: 258 259 260"]);
    desk.session.undo();
    assert_eq!(desk.session.model(), &before);
}
